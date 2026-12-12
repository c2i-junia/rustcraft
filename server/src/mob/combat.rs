//! What the players do to the mobs they aim at: blows, taking the wool of a sheep, and feeding
//! an animal its food (`breeding::feed`), and opening a trade with a villager. And the blows of
//! the players on each other (`PlayerBlow`, `land`), while the world lets them fight (`Duels`).

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use rand::Rng;
use shared::{
    messages::{NetworkAction, PlayerFrameInput, PlayerId},
    players::{
        blocks::{aim, held_item},
        bow::BowShot,
        constants::{
            GUST_CONE_DEGREES, GUST_LIFT, GUST_PUSH, GUST_RANGE, SLAM_DAMAGE, SLAM_RADIUS,
        },
        fencing::{self, Blow, Swing},
        game_mode::{DamageSource, MAX_HEALTH},
        hunger::BLOW_EXHAUSTION,
        melee::{self, Recharge, Strike, WeaponClass},
        progress::Achievement,
        shield::{self, Hit, Parry},
        simulation::TakenClicks,
        Player, ViewMode,
    },
    world::{
        aabb_ray_hit, depths::DepthTier, CombatStyle, DroppedItem, Enchantment, FaceDirectionExt,
        ItemId, ItemStack, Leash, MobAction, MobId, MobKind, MobTarget, ServerMob,
        KNOCKBACK_PER_LEVEL, LIFE_STEAL_PER_LEVEL, PLUNDER_PER_LEVEL,
    },
};

use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;

use crate::init::ServerLobby;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

use bevy::math::bounding::{Aabb3d, BoundingVolume, IntersectsVolume};
use shared::messages::{PlayerStruck, STRUCK_SEEN};
use shared::players::melee::StruckKind;
use shared::world::hostiles::line_of_sight;
use shared::world::{roll_loot, ChunkMap, LootState};

use super::villager::Trades;
use crate::world::dropped_items::DroppedItems;

/// Time between two meals given while the button is held.
const FEED_MS: u64 = 500;
/// How fast a full blow throws a player back, in blocks per second, before the weapon's
/// multipliers (`Player::knock_back`).
const PLAYER_KNOCK_BACK: f32 = 5.0;
/// Upward speed of a mob that takes a blow.
const KNOCK_SPEED: f32 = 4.0;
/// Horizontal speed of a mob that takes a blow, away from the player, in blocks per second:
/// above how fast it runs, so that it flies until it lands (`behavior::is_flung`).
const KNOCK_BACK_SPEED: f32 = 6.0;
/// Ticks after a blow during which the mob takes no other.
pub const MOB_INVULNERABILITY_TICKS: u32 = 10;
/// Ticks the guard of a Stumpling stays down after an axe knocked it aside: 4 seconds.
pub const GUARD_DOWN_TICKS: u32 = 4 * shared::TICKS_PER_SECOND as u32;
/// Ticks a mob hit flees from the player: 5 seconds.
pub const FLEE_TICKS: u32 = 5 * shared::TICKS_PER_SECOND as u32;

/// Time left before each player holding the right button feeds an animal again.
pub type BlowWaits = HashMap<PlayerId, u64>;

/// The recharge of the blows of each player (`melee::Recharge`): the server counts it from the
/// inputs, and a blow hurts by it.
pub type Recharges = HashMap<PlayerId, Recharge>;

/// The mobs, and what their changes touch.
pub struct MobWorld<'a> {
    pub mobs: &'a mut HashMap<MobId, ServerMob>,
    pub changed: &'a mut HashSet<MobId>,
    /// The mobs killed, taken out of the world (`ServerWorldMap::slain_mobs`).
    pub slain: &'a mut HashSet<MobId>,
    pub items: &'a mut DroppedItems,
    pub chunks: &'a mut ChunkMap,
    pub recharges: &'a mut Recharges,
    /// Time left before each player holding the right button feeds an animal again.
    pub feed_waits: &'a mut BlowWaits,
    pub trades: &'a mut Trades,
    /// The other players the player may strike, alive (`foes`).
    pub foes: &'a [Foe],
    /// Where the blows on the other players go, to be landed once both are at hand (`land`).
    pub blows: &'a mut Vec<PlayerBlow>,
    /// The kinds whose right clicks go to the mods (`ModEvents::mobs`), and where those clicks
    /// go, once per press (`ServerWorldMap::mod_mob_uses`).
    pub scripted: &'a [MobKind],
    pub scripted_uses: &'a mut Vec<(PlayerId, MobId)>,
    /// The shockwaves of the blows of the duel around their striker (`fencing::Blow::radius`:
    /// a mace's quake), with where they shake from, to be landed as the plunges are (`plunge`).
    pub shockwaves: &'a mut Vec<(PlayerBlow, Vec3)>,
    /// What the players threw by their blows (`fencing::Blow::Throw`: a dagger), to be added to
    /// the world.
    pub shots: &'a mut Vec<ServerMob>,
    /// What the training dummies tell the players who strike them (`dummy`).
    pub reports: &'a mut Vec<(PlayerId, shared::messages::LangText)>,
    /// Where the striker saw the mobs it aims at (`Rewind`).
    pub rewind: Rewind<'a>,
}

/// Where the blow of an input meets the mobs: in the boxes they had when its striker drew them
/// (`WorldHistory::seen_mob_box`), at the time of its click (`action_remote_tick`, its sub-tick
/// included), no further back than the cap of its client (`rewind::rewind_cap_ticks`), as a blow
/// on a player (`foes`). None of it, the present.
#[derive(Clone, Copy)]
pub struct Rewind<'a> {
    pub history: Option<&'a super::rewind::WorldHistory>,
    pub seen: Option<f64>,
    pub cap_ticks: f64,
}

impl Rewind<'_> {
    /// The box of the mob `id`, `mob`, where the striker saw it.
    fn mob_box(&self, id: MobId, mob: &ServerMob) -> Aabb3d {
        match self.history {
            Some(history) => history.seen_mob_box(id, mob, self.seen, self.cap_ticks),
            None => Aabb3d::new(mob.position, super::rewind::mob_half(mob)),
        }
    }
}

/// A player another one may strike: its id, its box as the striker saw it (`rewind`), which the
/// blow is tested against, and its box now.
#[derive(Clone, Copy, Debug)]
pub struct Foe {
    pub id: PlayerId,
    pub hitbox: Aabb3d,
    pub present: Aabb3d,
}

/// The players but `striker` that a blow may meet: those alive, each with its box where the
/// input of `striker` saw it (`WorldHistory::seen_box`), no further back than `cap_ticks`, the
/// cap of its client (`rewind::rewind_cap_ticks`). Empty while the input of `striker` does not
/// press the left button, which spares the work, unless it is `armed`: a blow of the duel may
/// strike with the button up (`Fencing::may_strike`).
pub fn foes<'a>(
    players: impl IntoIterator<Item = &'a Player>,
    striker: PlayerId,
    input: &PlayerFrameInput,
    (history, cap_ticks): (&super::rewind::WorldHistory, f64),
    armed: bool,
) -> Vec<Foe> {
    if !armed && !input.is_pressed(NetworkAction::LeftClick) {
        return Vec::new();
    }
    players
        .into_iter()
        .filter(|player| {
            player.id != striker && !player.is_dead() && !player.game_mode.is_spectator()
        })
        .map(|player| Foe {
            id: player.id,
            hitbox: history.seen_box(player, input.remote_tick, cap_ticks),
            present: Aabb3d::new(player.position, player.half_size()),
        })
        .collect()
}

/// Who may hurt whom among the players: `WorldRules::pvp`, which `world::rules` keeps here, and
/// the teams the mods put them in (`players.set-team`). Not saved.
#[derive(Clone, Debug)]
pub struct Duels {
    pub pvp: bool,
    teams: HashMap<PlayerId, String>,
    /// The teams each player was last sent (`ServerToClientMessage::PlayerTeams`).
    sent: HashMap<PlayerId, Vec<(PlayerId, String)>>,
}

impl Default for Duels {
    /// The game as it always was: the players may hurt each other, and none is in a team.
    fn default() -> Self {
        Self {
            pvp: true,
            teams: HashMap::new(),
            sent: HashMap::new(),
        }
    }
}

impl Duels {
    /// Whether `striker` may hurt `target`: a player may hurt itself (its own arrow), and
    /// another while the world lets them fight, unless they are in the same team.
    pub fn may_hurt(&self, striker: PlayerId, target: PlayerId) -> bool {
        if striker == target {
            return true;
        }
        self.pvp
            && match (self.teams.get(&striker), self.teams.get(&target)) {
                (Some(a), Some(b)) => a != b,
                _ => true,
            }
    }

    /// Puts `player` in `team`; none, or an empty name, takes it out of its team.
    pub fn set_team(&mut self, player: PlayerId, team: Option<String>) {
        match team.filter(|team| !team.is_empty()) {
            Some(team) => {
                self.teams.insert(player, team);
            }
            None => {
                self.teams.remove(&player);
            }
        }
    }

    /// The team of `player`, if it is in one.
    pub fn team(&self, player: PlayerId) -> Option<&str> {
        self.teams.get(&player).map(String::as_str)
    }

    /// The teams to send to each of `players` whose plates do not show them as they are: every
    /// team, by player id. A player who joins while none is in a team is sent nothing.
    pub fn teams_to_send(
        &mut self,
        players: &[PlayerId],
    ) -> Vec<(PlayerId, Vec<(PlayerId, String)>)> {
        self.sent.retain(|id, _| players.contains(id));
        let mut teams: Vec<(PlayerId, String)> = self
            .teams
            .iter()
            .map(|(&id, team)| (id, team.clone()))
            .collect();
        teams.sort_unstable();
        let mut out = Vec::new();
        for &id in players {
            let known = self
                .sent
                .get(&id)
                .map_or(teams.is_empty(), |sent| *sent == teams);
            if !known {
                self.sent.insert(id, teams.clone());
                out.push((id, teams.clone()));
            }
        }
        out
    }
}

/// Sends each player the teams of the players when they changed (`Duels::teams_to_send`), which
/// its plates show.
pub fn send_teams_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
) {
    let players: Vec<PlayerId> = lobby.players.keys().copied().collect();
    for (id, teams) in world_map.duels.teams_to_send(&players) {
        server.send_game_message(id, ServerToClientMessage::PlayerTeams(teams));
    }
}

/// A blow of a player on another, reckoned from the input of the striker (`interact`) and landed
/// once both players are at hand (`land`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerBlow {
    pub striker: PlayerId,
    pub target: PlayerId,
    pub damage: u32,
    /// Where the striker looked, which throws the target when they stand in each other; else
    /// it is thrown away from the striker. And how fast, in blocks per second.
    pub away: Vec3,
    pub strength: f32,
    /// Whether it knocks down the shield that parries it: an axe's. Under crossing blades, it
    /// drains the posture of a guard faster instead (`fencing::AXE_POSTURE`).
    pub breaks_shields: bool,
    /// Whether it is a critical blow (`melee::is_critical`), or an aerial one under crossing
    /// blades, which the players near see.
    pub critical: bool,
    /// The blow of the duel it is under crossing blades (`fencing::Swing`); none under the
    /// classic rules.
    pub swing: Option<Swing>,
    /// The hotbar slot of the weapon, and the weapon, which a blow that lands wears.
    pub slot: u32,
    pub held: Option<ItemId>,
    /// The share of the damage the weapon gives back as health, in percent.
    pub life_steal: u32,
    /// Whether it gained enough momentum to be shown so (`fencing::SHOWN_MOMENTUM`).
    pub momentum: bool,
    /// Whether it is the sweep of a sword's blow on another target, which met this one beside
    /// it (`sweep_foes`).
    pub swept: bool,
}

/// Lands `blow` of `striker` on `target`, judged at present. Nothing happens unless the world
/// lets them fight (`Duels::may_hurt`), or to a target dead or that takes no damage. A target
/// under a spawn shield (`Player::damage_immune`) takes nothing, not even a push or a stun, and
/// the players near see the blow stopped (`StruckKind::Shielded`). Then the classic rules
/// (`land_classic`) or the duel's under crossing blades (`land_crossed`). Returns what the blow
/// did, which the players near are shown (`PlayerStruck`); none when it did nothing.
pub fn land(
    blow: &PlayerBlow,
    striker: &mut Player,
    target: &mut Player,
    duels: &Duels,
) -> Option<StruckKind> {
    if !duels.may_hurt(striker.id, target.id)
        || striker.is_dead()
        || target.is_dead()
        || !target.game_mode.takes_damage()
    {
        return None;
    }
    if target.damage_immune {
        return Some(StruckKind::Shielded);
    }
    match blow.swing {
        Some(swing) => land_crossed(blow, swing, striker, target),
        None => land_classic(blow, striker, target),
    }
}

/// Where `blow` of `striker` throws `target`: away from the striker; straight ahead of it when
/// they stand in each other.
fn away_from(blow: &PlayerBlow, striker: &Player, target: &Player) -> Vec3 {
    (target.position - striker.position)
        .with_y(0.0)
        .try_normalize()
        .unwrap_or(blow.away)
}

/// What a blow of `damage` that landed gives its striker: the weapon wears and gives back health,
/// and the striker tires.
fn strike_back(blow: &PlayerBlow, striker: &mut Player, damage: u32) {
    striker.exhaust(BLOW_EXHAUSTION);
    if let Some(item) = blow.held {
        striker.wear_tool(blow.slot, item.blow_wear());
    }
    if blow.life_steal > 0 {
        let healed = (damage * blow.life_steal / 100).max(1);
        striker.health = (striker.health + healed).min(MAX_HEALTH);
    }
    if blow.held.is_some_and(drinks_blood) {
        striker.health = (striker.health + DRAINED_HEALTH).min(MAX_HEALTH);
    }
}

/// `land` under the classic rules: a target still invulnerable from a hit
/// (`INVULNERABILITY_TICKS`, as for the mobs) takes nothing, the blow swings for nothing. A
/// shield raised toward the striker parries it, and an axe knocks the shield down; else the
/// target is hurt as by a mob (its armour takes its share, `Player::hurt`) and thrown back.
fn land_classic(
    blow: &PlayerBlow,
    striker: &mut Player,
    target: &mut Player,
) -> Option<StruckKind> {
    if target.invulnerable_ticks > 0 {
        return None;
    }
    let away = away_from(blow, striker, target);
    let source = DamageSource::Player(striker.id);
    if let Some(parry) = target.parry(striker.position, blow.damage, source, blow.breaks_shields) {
        // The shield takes the push, a little of it
        target.knock_back(away, blow.strength * 0.3);
        if let Some(item) = blow.held {
            striker.wear_tool(blow.slot, item.blow_wear());
        }
        return Some(match parry {
            Parry::KnockedDown => StruckKind::ShieldDown,
            _ => StruckKind::Parried,
        });
    }
    if !target.hurt(blow.damage, source) {
        return None;
    }
    target.knock_back(away, blow.strength);
    strike_back(blow, striker, blow.damage);
    Some(if target.is_dead() {
        StruckKind::Kill
    } else if blow.critical {
        StruckKind::Critical
    } else {
        StruckKind::Plain
    })
}

/// `land` under crossing blades (`fencing`). A target dodging or just up from a tech is
/// untouchable: the blow swings for nothing, which the players near see
/// (`StruckKind::Dodged`). An axe's hook pulls the raised guard of a target it faces aside
/// (`Fencing::hook`), and hurts not. The guard of the target toward the striker, its shield's or
/// its weapon's, meets the blow (`Player::guard`): a shield stops its damage, a weapon lets half
/// of it through, which may kill, and neither is stunned. Raised just before, the striker of a
/// weapon's guard staggers and takes ripostes; else the guard loses posture, and breaks when it has none left,
/// and the long guard of a spear pushes the striker back (`WeaponClass::guard_push`). A
/// shockwave (a plunge, a quake) is never parried perfectly (`Hit::Shockwave`).
/// Else the blow hurts the target with no moment untouchable after (its hitstun stands for it;
/// the moment a creature or a fall gave stays): half as much again for a riposte, twice as much
/// for a dagger's blow in its back (`fencing::backstab`), less for each hit already taken in the
/// chain (`fencing::chained_damage`), and the target is stunned (a shield's bash staggers it)
/// and thrown (`Player::throw`: the push adds to its velocity, bent by the way it holds), by a
/// finisher, a plunge and a sweep higher; but neither while it swings a mace
/// (`Fencing::armoured`).
fn land_crossed(
    blow: &PlayerBlow,
    swing: Swing,
    striker: &mut Player,
    target: &mut Player,
) -> Option<StruckKind> {
    if target.fencing.untouchable_ms > 0 {
        return Some(StruckKind::Dodged);
    }
    let look = target.camera_transform.forward().as_vec3();
    if swing.blow == Blow::Hook {
        let raised = shield::is_raised(target) || target.fencing.guard_ms > 0;
        if !raised || !shield::in_front(look, target.position, striker.position) {
            return None;
        }
        target.fencing.hook();
        target.shield_ms = 0;
        return Some(StruckKind::Hooked);
    }
    let away = away_from(blow, striker, target);
    let posture = fencing::posture_damage(swing.blow, blow.breaks_shields, false);
    let source = DamageSource::Player(striker.id);
    let hit = if swing.blow.radius().is_some() {
        Hit::Shockwave { posture, source }
    } else {
        Hit::Blow { posture, source }
    };
    if let Some(parry) = target.guard(striker.position, blow.damage, hit) {
        if let Some(item) = blow.held {
            striker.wear_tool(blow.slot, item.blow_wear());
        }
        if target.is_dead() {
            return Some(StruckKind::Kill);
        }
        return Some(match parry {
            Parry::Perfect { shield } => {
                if !shield {
                    striker
                        .fencing
                        .stagger(fencing::PARRIED_STAGGER_MS, fencing::PARRIED_RIPOSTE_MS);
                }
                StruckKind::PerfectParry
            }
            Parry::Broken => {
                target.throw(away, blow.strength * 0.3);
                StruckKind::GuardBroken
            }
            Parry::Blocked | Parry::KnockedDown => {
                // The guard takes the push, a little of it
                target.throw(away, blow.strength * 0.3);
                // and a spear's keeps the striker at its point
                let push = WeaponClass::of(target.fencing.held()).guard_push();
                if push > 0.0 && target.shield_ms == 0 {
                    striker.throw(-away, push);
                }
                StruckKind::Parried
            }
        });
    }
    let riposte = target.fencing.take_riposte();
    let backstab = WeaponClass::of(blow.held).backstabs()
        && matches!(swing.blow, Blow::Light | Blow::Finisher)
        && fencing::backstab(look, target.position, striker.position);
    let damage = fencing::chained_damage(blow.damage, target.chain_hits);
    let factor = if riposte {
        fencing::RIPOSTE_FACTOR
    } else {
        1.0
    } * if backstab {
        fencing::BACKSTAB_FACTOR
    } else {
        1.0
    };
    let damage = (damage as f32 * factor).round() as u32;
    if !target.hurt_crossed(damage, source) {
        return None;
    }
    target.chain_hits = target.chain_hits.saturating_add(1);
    if !target.fencing.armoured() {
        if swing.blow == Blow::Bash {
            target.fencing.stagger(fencing::BASH_STAGGER_MS, 0);
        } else {
            target.fencing.stun(swing.blow.hitstun_ms());
        }
        target.throw(away, blow.strength);
        target.fencing.thrown = !target.is_flying;
        target.thrower = Some(striker.id);
        if let (Some(lift), false) = (swing.blow.knock_back().1, target.is_flying) {
            let frame = target.gravity;
            let mut velocity = frame.to_local(target.velocity);
            velocity.y = velocity.y.max(lift);
            target.velocity = frame.to_world(velocity);
        }
    }
    strike_back(blow, striker, damage);
    Some(if target.is_dead() {
        StruckKind::Kill
    } else if riposte {
        StruckKind::Riposte
    } else if backstab {
        StruckKind::Backstab
    } else if swing.blow.radius().is_some() {
        StruckKind::Plunge
    } else if swing.blow == Blow::Sweep || blow.swept {
        StruckKind::Sweep
    } else if matches!(swing.blow, Blow::Shove | Blow::Bash) {
        StruckKind::Shove
    } else if swing.blow.is_held() {
        StruckKind::Held
    } else if swing.blow == Blow::Finisher {
        StruckKind::Finisher
    } else if blow.momentum {
        StruckKind::Momentum
    } else if blow.critical {
        StruckKind::Critical
    } else {
        StruckKind::Plain
    })
}

/// Sends each blow of the players on each other of the tick (`ServerWorldMap::player_strikes`)
/// to the players within `STRUCK_SEEN` blocks of its target, and what the training dummies told
/// the players (`ServerWorldMap::training_reports`) over their hotbars.
pub fn send_strikes_system(mut world_map: ResMut<ServerWorldMap>, mut server: ResMut<RenetServer>) {
    for (player, report) in std::mem::take(&mut world_map.training_reports) {
        server.send_game_message(player, ServerToClientMessage::ModLangActionBar(report));
    }
    if world_map.player_strikes.is_empty() {
        return;
    }
    let strikes = std::mem::take(&mut world_map.player_strikes);
    for player in world_map.players.values() {
        for &struck in &strikes {
            if player.position.distance(struck.at) <= STRUCK_SEEN {
                server.send_game_message(player.id, ServerToClientMessage::PlayerStruck(struck));
            }
        }
    }
}

/// A swing of a player's weapon: how far it was recharged, and under crossing blades which blow
/// of the duel it is (`fencing::Swing`), always full.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swung {
    pub charge: f32,
    pub crossed: Option<Swing>,
}

impl Swung {
    /// Whether the swing of `player` is a critical blow (`melee::is_critical`), or an aerial one
    /// under crossing blades.
    fn critical(self, player: &Player) -> bool {
        match self.crossed {
            Some(swing) => swing.aerial,
            None => melee::is_critical(
                self.charge,
                player.on_ground,
                -player.velocity.y,
                player.is_flying || player.is_swimming,
            ),
        }
    }

    /// The damage of the swing for a weapon of `base` points.
    fn damage(self, base: u32, critical: bool) -> u32 {
        match self.crossed {
            Some(swing) => swing.damage(base),
            None => melee::blow_damage(base, self.charge, critical),
        }
    }

    /// What the swing multiplies the throw back by: a finisher's and a lunge's throw further.
    fn knock_back(self) -> f32 {
        self.crossed.map_or(1.0, |swing| swing.blow.knock_back().0)
    }
}

/// The swing of `player` in `input`, if it makes one: under crossing blades the blow its fencing
/// stepped to as the move of the input began (`stepped`: `fencing::step_player` in
/// `movement::start_move`, where the client's prediction steps it too), else that of the
/// recharge of the classic rules, which every input counts toward.
fn swing_of(
    player: &Player,
    input: &PlayerFrameInput,
    stepped: Option<Swing>,
    recharges: &mut Recharges,
) -> Option<Swung> {
    // a spectator strikes nothing
    if player.game_mode.is_spectator() {
        return None;
    }
    if player.combat == CombatStyle::Crossed {
        return stepped.map(|swing| Swung {
            charge: 1.0,
            crossed: Some(swing),
        });
    }
    let left = input.is_pressed(NetworkAction::LeftClick);
    let charge = recharges.entry(player.id).or_default().step(
        held_item(player, input),
        left && !player.is_dead(),
        input.delta_ms,
    )?;
    Some(Swung {
        charge,
        crossed: None,
    })
}

/// The blow of `player` on the player `target`, seen with its middle at `at`, with the swing
/// `swing`, into `blows`. Under crossing blades a blow but a lunge (whose dash is its own) and
/// a hook gains the momentum of the player toward the target (`fencing::momentum`): that much
/// more damage and throw; a spear's charge gains by that speed instead
/// (`fencing::charge_gain`). A full blow of a sword on the ground sweeps the other players
/// beside the target (`sweep_foes`).
fn strike_foe(
    player: &mut Player,
    input: &PlayerFrameInput,
    swing: Swung,
    (target, at): (PlayerId, Vec3),
    (foes, blows): (&[Foe], &mut Vec<PlayerBlow>),
) {
    let mut blow = blow_of(player, input, swing, target);
    if let Some(crossed) = swing.crossed {
        let toward = player
            .gravity
            .to_local(at - player.position)
            .xz()
            .normalize_or_zero();
        let speed = player.pace.dot(toward);
        let gained = match crossed.blow {
            Blow::Lunge | Blow::Hook => 0.0,
            Blow::Charge => fencing::charge_gain(speed),
            _ => fencing::momentum(speed, player.fencing.kick_momentum()),
        };
        blow.damage = (blow.damage as f32 * (1.0 + gained)).round() as u32;
        blow.strength *= 1.0 + gained;
        blow.momentum = gained >= fencing::SHOWN_MOMENTUM;
    }
    blows.push(blow);
    sweep_foes(player, input, swing, (Some(target), at), foes, blows);
}

/// Under crossing blades, the sweep of a full blow of a sword of `player` on the ground
/// (`melee::sweeps`) that met what stood with its middle at `at` (the player `struck`, or a
/// creature): each other player beside it and ahead of the striker, where the striker saw it
/// (`melee::in_sweep`), takes a third of the blow (`melee::sweep_damage`) and half its push.
fn sweep_foes(
    player: &Player,
    input: &PlayerFrameInput,
    swing: Swung,
    (struck, at): (Option<PlayerId>, Vec3),
    foes: &[Foe],
    blows: &mut Vec<PlayerBlow>,
) {
    let Some(crossed) = swing.crossed else {
        return;
    };
    let class = WeaponClass::of(held_item(player, input));
    if !matches!(crossed.blow, Blow::Light | Blow::Finisher)
        || !melee::sweeps(class, swing.charge, player.on_ground)
    {
        return;
    }
    let forward = input.camera.forward().as_vec3();
    for foe in foes {
        let center = Vec3::from(foe.hitbox.center());
        if Some(foe.id) == struck || !melee::in_sweep(player.position, forward, at, center) {
            continue;
        }
        let blow = blow_of(player, input, swing, foe.id);
        blows.push(PlayerBlow {
            damage: melee::sweep_damage(blow.damage),
            strength: blow.strength * 0.5,
            swept: true,
            ..blow
        });
    }
}

/// Under crossing blades, the blow of the swing `swing` of `player` that strikes no target: a
/// throw (`throw_dagger`) into `world.shots`, or a shockwave around its feet (a mace's quake)
/// into `world.shockwaves`. Returns whether it was one.
fn strike_around(
    player: &mut Player,
    input: &PlayerFrameInput,
    swing: Swung,
    world: &mut MobWorld,
) -> bool {
    let Some(crossed) = swing.crossed else {
        return false;
    };
    if crossed.blow == Blow::Throw {
        world.shots.extend(throw_dagger(player, input, crossed));
        return true;
    }
    if crossed.blow.radius().is_none() {
        return false;
    }
    let feet = player.position - player.gravity.up() * (player.height / 2.0);
    let blow = blow_of(player, input, swing, player.id);
    world.shockwaves.push((blow, feet));
    true
}

/// The dagger of `player` in its hand, thrown by its held blow (`fencing::Blow::Throw`) along
/// its look: out of the hand but in creative, it flies as a throwing axe does
/// (`arrow::arrow`), hurts as the throw, and falls back as itself, worn as it was.
fn throw_dagger(player: &mut Player, input: &PlayerFrameInput, swing: Swing) -> Option<ServerMob> {
    let stack = *player.inventory.inner.get(&input.hotbar_slot)?;
    if stack.item_id != ItemId::Dagger {
        return None;
    }
    let creative = player.game_mode.is_creative();
    if !creative {
        player
            .inventory
            .remove_item_from_stack(input.hotbar_slot, 1);
    }
    let base = player
        .effects
        .weakened(stack.item_id.attack_damage() + stack.bonus_blow_damage());
    let shot = BowShot {
        power: 1.0,
        damage: swing.damage(base),
        recoverable: !creative,
        ammo: ItemId::Dagger,
        pierce: 0,
        ammo_type: stack.item_type,
        flame: 0,
    };
    let look = input.camera.forward().as_vec3();
    Some(super::arrow::arrow(
        player.id,
        player.standing_eyes(),
        look,
        shot,
    ))
}

/// The blow of a plunge of `player` landing in `input` after a fall of `fallen` blocks
/// (`MovementOutcome::plunged`): that of its weapon, as its blow of the duel
/// (`WeaponClass::air_blow`: a plunge, a spear's dive, a mace's crush, harder from higher,
/// `fencing::crush_factor`), to be landed on each player its shockwave meets (`plunge`); its
/// target is the player itself until then.
pub fn plunge_blow(player: &Player, input: &PlayerFrameInput, fallen: f32) -> PlayerBlow {
    let air = WeaponClass::of(held_item(player, input)).air_blow();
    let swing = Swung {
        charge: 1.0,
        crossed: Some(Swing {
            blow: air,
            aerial: false,
        }),
    };
    let mut blow = blow_of(player, input, swing, player.id);
    if air == Blow::Crush {
        blow.damage = (blow.damage as f32 * fencing::crush_factor(fallen)).round() as u32;
    }
    blow
}

/// The blow of `player` on the player `target` with the swing `swing` of the weapon it holds in
/// `input`.
fn blow_of(
    player: &Player,
    input: &PlayerFrameInput,
    swing: Swung,
    target: PlayerId,
) -> PlayerBlow {
    let held = held_item(player, input);
    let charge = swing.charge;
    let class = WeaponClass::of(held);
    let weapon = player
        .inventory
        .inner
        .get(&input.hotbar_slot)
        .filter(|_| held.is_some());
    let base = held.map_or(1, |item| item.attack_damage())
        + weapon.map_or(0, |weapon| weapon.bonus_blow_damage());
    let base = player.effects.weakened(base);
    let critical = swing.critical(player);
    let knockback = weapon.map_or(0, |weapon| {
        weapon.enchantment_level(Enchantment::Knockback) * KNOCKBACK_PER_LEVEL
    });
    PlayerBlow {
        striker: player.id,
        target,
        damage: swing.damage(base, critical),
        away: input.camera.forward().as_vec3(),
        strength: PLAYER_KNOCK_BACK
            * (0.5 + 0.5 * charge)
            * class.knock_back()
            * swing.knock_back()
            * (1.0 + knockback as f32 / 100.0),
        breaks_shields: class.breaks_shields(),
        critical,
        swing: swing.crossed,
        slot: input.hotbar_slot,
        held,
        life_steal: weapon.map_or(0, |weapon| {
            weapon.enchantment_level(Enchantment::LifeSteal) * LIFE_STEAL_PER_LEVEL
        }),
        momentum: false,
        swept: false,
    }
}

/// What the input of a player aims at, judged as it comes, before the input does anything: the
/// player its blow would strike, where the striker saw it (`Foe::hitbox`: the geometry favours
/// the striker) but only with nothing solid between them now, and the nearest mob, each within
/// its reach and before any block; the player only when nearer than the mob. And the rhythm of
/// its blows before the input, which a training dummy tells.
pub struct Aim {
    foe: Option<(PlayerId, Vec3)>,
    mob: Option<MobId>,
    held: Option<ItemId>,
    cadence: Option<(u32, u32)>,
}

impl Aim {
    pub fn of(player: &Player, input: &PlayerFrameInput, world: &MobWorld) -> Self {
        let held = held_item(player, input);
        let mut aim = Self {
            foe: None,
            mob: None,
            held,
            cadence: player.fencing.cadence(),
        };
        if player.is_dead() {
            return aim;
        }
        let Some(reach) = Reach::of(player, input, held, world.chunks) else {
            return aim;
        };
        let mob = aimed_mob(player, &reach, world);
        aim.foe = world
            .foes
            .iter()
            .filter(|foe| reach.in_sight(&foe.present, world.chunks))
            .filter_map(|foe| Some((foe, reach.hit(&foe.hitbox)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|&(_, d)| mob.is_none_or(|(_, mob)| d < mob))
            .map(|(foe, _)| (foe.id, Vec3::from(foe.hitbox.center())));
        aim.mob = mob.map(|(id, _)| id);
        aim
    }

    /// The mob aimed at, for the benchmarks.
    #[cfg(test)]
    pub fn aimed_mob(&self) -> Option<MobId> {
        self.mob
    }
}

/// Runs the right click of `input` on the mob the player aims at (`Aim`), if any: feeding,
/// shearing, trading, riding... And tells which clicks go to what the player aims at, which the
/// block behind it does not get, whose state is told again to the client (`TakenClicks`): the
/// left one, which strikes it (`strike`), the right one an axe's hook (which strikes too) and
/// what the right click did to the mob. The fencing, the bow, the shield and the move still see
/// both, as the client's prediction does.
pub fn interact(
    player: &mut Player,
    input: &PlayerFrameInput,
    aim: &Aim,
    world: &mut MobWorld,
    rng: &mut impl Rng,
) -> TakenClicks {
    let left = input.is_pressed(NetworkAction::LeftClick);
    let right = input.is_pressed(NetworkAction::RightClick);
    let feed_wait = world.feed_waits.entry(player.id).or_default();
    *feed_wait = if right {
        feed_wait.saturating_sub(input.delta_ms.min(100))
    } else {
        0
    };
    // A trade opens on a press, not while the button stays held after another click
    let pressed = world.trades.press(player.id, right);
    if player.is_dead() || !(left || right) {
        return TakenClicks::default();
    }
    let held = aim.held;
    // An axe's hook, on the right button, strikes as a blow does
    let hooks = right && player.combat == CombatStyle::Crossed && WeaponClass::of(held).hooks();
    // A player before the mob takes the blow
    if aim.foe.is_some() && (left || hooks) {
        return TakenClicks { left, right: hooks };
    }
    let Some(id) = aim.mob else {
        return TakenClicks::default();
    };
    let Some(mob) = world.mobs.get_mut(&id) else {
        return TakenClicks::default();
    };
    // A right click on a mob of a kind of the mods is theirs, in place of the rest
    let scripted = right && world.scripted.contains(&mob.kind);
    if scripted && pressed {
        world.scripted_uses.push((player.id, id));
    }
    let right = right && !scripted;
    // A right click sneaking sets a training dummy to spar, or to rest: a plain one raises the
    // guard against it
    if right && !left && player.is_sneaking && mob.kind.is_dummy() {
        if pressed {
            super::dummy::toggle(mob);
            world.changed.insert(id);
            let key = if super::dummy::spars(mob) {
                "dummy.spars"
            } else {
                "dummy.rests"
            };
            world.reports.push((
                player.id,
                shared::messages::LangText {
                    key: key.to_string(),
                    args: Vec::new(),
                },
            ));
        }
        return TakenClicks {
            left: false,
            right: true,
        };
    }
    // An animal held its food is fed, rather than the player eating it
    let feeds = right && held.is_some_and(|item| mob.kind.eats(item));
    let shears = right
        && !feeds
        && mob.kind == MobKind::Sheep
        && !mob.is_young()
        // It is drawn, or cast
        && held != Some(ItemId::Bow)
        && held != Some(ItemId::FishingRod)
        && !held.is_some_and(|i| i.spawned_mob().is_some() || i.food_value().is_some());
    // Nothing hurts a villager
    let villager = mob.kind.is_villager();
    // A bow being drawn is not let go by what it sweeps over
    let trades = right && villager && player.bow_draw_ms == 0;
    // A cow gives its milk to a bucket
    let milks =
        right && held == Some(ItemId::Bucket) && mob.kind == MobKind::Cow && !mob.is_young();
    let mine = mob.owner.as_deref() == Some(player.name.as_str());
    let saddles = right
        && held == Some(ItemId::Saddle)
        && mob.kind.is_steed()
        && !mob.saddled
        && !mob.is_young()
        && mine;
    // A lead ties an animal to the hand, or takes it from its post
    let led = Leash::Player(player.name.clone());
    let leashes = right
        && held == Some(ItemId::Lead)
        && mob.kind.is_leashable()
        && mob.leash.as_ref() != Some(&led);
    let unleashes = right && !leashes && !feeds && mob.leash.as_ref() == Some(&led);
    let armours = right
        && held.is_some_and(|item| item.horse_armour().is_some())
        && mob.kind == MobKind::Horse
        && !mob.is_young()
        && mine;
    let chests = right
        && held == Some(ItemId::Chest)
        && mob.kind.carries_chest()
        && mob.pack.is_none()
        && !mob.is_young()
        && mine;
    // A furnace minecart takes a fuel, and pushes itself away from the player
    let fuels = right
        && mob.kind == MobKind::FurnaceMinecart
        && held.is_some_and(|item| shared::world::fuel_ticks(item).is_some());
    let sits = right
        && mob.kind.sits()
        && mine
        && !feeds
        && !leashes
        && !unleashes
        && !player.is_sneaking
        && player.bow_draw_ms == 0
        && !held.is_some_and(|i| i.spawned_mob().is_some() || i == ItemId::FishingRod);
    let mounts = right
        && !feeds
        && !saddles
        && !leashes
        && !unleashes
        && !armours
        && !chests
        && !milks
        && !shears
        && player.bow_draw_ms == 0
        && player.riding.is_none()
        && !player.is_sneaking
        && !held.is_some_and(|i| i.spawned_mob().is_some())
        && super::riding::free_seat(mob, &player.name).is_some();
    let tends = leashes || unleashes || armours || chests || sits || fuels;
    if !left && !hooks && !shears && !feeds && !trades && !saddles && !mounts && !milks && !tends {
        return TakenClicks {
            left: false,
            right: scripted,
        };
    }
    // The block behind is told again to the client
    let target = shared::players::blocks::aim(
        world.chunks,
        &input.camera,
        &player.position,
        input.view_mode,
        held,
    );
    if let Some(target) = target {
        world.chunks.touch_block(target.position);
        world
            .chunks
            .touch_block(target.position + target.face.to_ivec3());
    }
    let mut drops = Vec::new();
    if shears && !mob.sheared {
        mob.sheared = true;
        world.changed.insert(id);
        drops.push((ItemId::Wool, rng.gen_range(1..=2)));
    }
    if feeds {
        if let (0, Some(item)) = (*feed_wait, held) {
            *feed_wait = FEED_MS;
            let wild = mob.owner.is_none();
            if super::breeding::feed(mob, &player.name, item, rng) {
                if wild && mob.owner.is_some() {
                    player.earn(Achievement::Animal);
                }
                player
                    .inventory
                    .remove_item_from_stack(input.hotbar_slot, 1);
                world.changed.insert(id);
            }
        }
    }
    if trades && pressed {
        world.trades.open.insert(player.id, id);
    }
    if saddles && pressed {
        mob.saddled = true;
        player
            .inventory
            .remove_item_from_stack(input.hotbar_slot, 1);
        world.changed.insert(id);
    }
    if tends && pressed {
        let slot = input.hotbar_slot;
        if leashes {
            // One from its post is taken back in hand, the lead it wears with it
            if mob.leash.is_none() {
                player.inventory.remove_item_from_stack(slot, 1);
            }
            mob.leash = Some(led.clone());
        } else if unleashes {
            mob.leash = None;
            give(player, ItemId::Lead, &mut drops);
        } else if armours {
            if let Some(worn) = mob.horse_armour.take() {
                give(player, worn, &mut drops);
            }
            mob.horse_armour = held;
            player.inventory.remove_item_from_stack(slot, 1);
        } else if chests {
            mob.pack = Some(Box::default());
            player.inventory.remove_item_from_stack(slot, 1);
        } else if sits {
            super::companions::toggle_sit(mob);
        } else if let (true, Some(fuel)) = (fuels, held) {
            stoke(mob, player.position, fuel);
            player.inventory.remove_item_from_stack(slot, 1);
            if let Some(remains) = shared::world::fuel_remains(fuel) {
                give(player, remains, &mut drops);
            }
        }
        world.changed.insert(id);
    }
    if milks && pressed {
        milk(player, input.hotbar_slot, &mut drops);
    }
    if mounts && pressed {
        super::riding::mount(player, id, mob, rng);
        world.changed.insert(id);
    }
    drop_loot(world.items, drops, mob.position);
    TakenClicks {
        left,
        right: scripted
            || shears
            || feeds
            || trades
            || saddles
            || tends
            || milks
            || mounts
            || hooks,
    }
}

/// The blow of `player` in `input`, once its fencing stepped as its move began (`stepped`): its
/// swing (`swing_of`) strikes the player it aims at (`Aim`) where it saw it, into
/// `world.blows` (`strike_foe`), else the mob it aims at, at once. A throw and a quake strike
/// no one target (`strike_around`). An axe's hook knocks the guard of a Stumpling aside, and
/// hurts not; a blow on a mob still invulnerable swings for nothing, the bark of a Stumpling
/// parries all but an axe's, and nothing hurts a villager.
pub fn strike(
    player: &mut Player,
    input: &PlayerFrameInput,
    aim: &Aim,
    stepped: Option<Swing>,
    world: &mut MobWorld,
    rng: &mut impl Rng,
) {
    // Every input counts toward the recharge, whatever the player aims at
    let swing = swing_of(player, input, stepped, world.recharges);
    // A throw and a quake strike no one target
    let Some(swing) = swing.filter(|&swing| !strike_around(player, input, swing, world)) else {
        return;
    };
    if player.is_dead() {
        return;
    }
    if let Some(target) = aim.foe {
        strike_foe(player, input, swing, target, (world.foes, world.blows));
        return;
    }
    let Some(id) = aim.mob else {
        return;
    };
    let Some(mob) = world.mobs.get_mut(&id) else {
        return;
    };
    if swing.crossed.map(|crossed| crossed.blow) == Some(Blow::Hook) {
        if mob.kind.guards()
            && mob.guard_down == 0
            && shield::in_front(mob.rotation * Vec3::Z, mob.position, player.position)
        {
            mob.guard_down = GUARD_DOWN_TICKS;
            mob.parries = mob.parries.wrapping_add(1);
            world.changed.insert(id);
        }
        return;
    }
    let held = aim.held;
    let position = mob.position;
    let mut drops = Vec::new();
    let mut sweep = None;
    let mut rallies = false;
    if !mob.kind.is_villager() {
        let charge = swing.charge;
        let class = WeaponClass::of(held);
        let guarded = mob.kind.guards()
            && mob.guard_down == 0
            && shield::in_front(mob.rotation * Vec3::Z, mob.position, player.position);
        if guarded && mob.hurt_ticks == 0 && !class.breaks_shields() {
            // Its bark parries the blow
            mob.hurt_ticks = MOB_INVULNERABILITY_TICKS;
            mob.parries = mob.parries.wrapping_add(1);
            world.changed.insert(id);
            if let Some(item) = held {
                player.wear_tool(input.hotbar_slot, item.blow_wear());
            }
        } else if mob.hurt_ticks == 0 {
            if guarded {
                // An axe knocks the guard aside, and the blow lands
                mob.guard_down = GUARD_DOWN_TICKS;
                mob.parries = mob.parries.wrapping_add(1);
            }
            player.exhaust(BLOW_EXHAUSTION);
            let away = (mob.position - player.position)
                .with_y(0.0)
                .try_normalize()
                .unwrap_or_else(|| input.camera.forward().with_y(0.0).normalize_or_zero());
            let weapon = player.inventory.inner.get(&input.hotbar_slot);
            let sharpness = weapon.filter(|_| held.is_some());
            let base = mob.kind.blow_damage(held)
                + sharpness.map_or(0, |weapon| weapon.bonus_blow_damage());
            let base = player.effects.weakened(base);
            let critical = swing.critical(player);
            let sweeps = melee::sweeps(class, charge, player.on_ground);
            let damage = swing.damage(base, critical);
            // Splatted against a wall, the mob takes a riposte (`behavior::splat`)
            let riposte = std::mem::take(&mut mob.exposed_ticks) > 0;
            let damage = if riposte {
                (damage as f32 * fencing::RIPOSTE_FACTOR).round() as u32
            } else {
                damage
            };
            // A hurried blow throws the mob back less far
            let knockback = weapon.map_or(0, |weapon| {
                weapon.enchantment_level(Enchantment::Knockback) * KNOCKBACK_PER_LEVEL
            });
            let push = away
                * KNOCK_BACK_SPEED
                * (0.5 + 0.5 * charge)
                * class.knock_back()
                * swing.knock_back()
                * (1.0 + knockback as f32 / 100.0);
            let life_steal = weapon.map_or(0, |weapon| {
                weapon.enchantment_level(Enchantment::LifeSteal) * LIFE_STEAL_PER_LEVEL
            });
            let dies = wound(mob, player.id, damage, push);
            // A training dummy tells the blow, and is healed and still at once
            let dies = if mob.kind.is_dummy() {
                let blow = swing.crossed.map(|crossed| crossed.blow);
                let chain = player.fencing.chain();
                let report = super::dummy::blow_report(damage, blow, chain, aim.cadence);
                world.reports.push((player.id, report));
                mob.damage = 0;
                mob.hurt_ticks = super::dummy::HURT_TICKS;
                mob.velocity = Vec3::ZERO;
                (mob.action, mob.target) = (MobAction::Idle, MobTarget::None);
                false
            } else {
                dies
            };
            // Under crossing blades the blow throws it: into a wall fast enough, it splats
            mob.thrown = swing.crossed.is_some()
                && !mob.kind.is_boss()
                && !mob.pinned
                && !mob.kind.is_dummy();
            if life_steal > 0 && damage > 0 {
                // At least a point of health for a blow that hurt
                let healed = (damage * life_steal / 100).max(1);
                player.health = (player.health + healed).min(MAX_HEALTH);
            }
            if held.is_some_and(drinks_blood) {
                player.health = (player.health + DRAINED_HEALTH).min(MAX_HEALTH);
            }
            mob.struck = if critical || riposte {
                Some(Strike::Critical)
            } else if sweeps {
                Some(Strike::Sweep)
            } else {
                None
            };
            if sweeps {
                sweep = Some(melee::sweep_damage(damage));
            }
            world.changed.insert(id);
            if let Some(item) = held {
                player.wear_tool(input.hotbar_slot, item.blow_wear());
            }
            if dies {
                defeat(player, id, world, rng, &mut drops);
            } else {
                rallies = true;
            }
        }
    }
    drop_loot(world.items, drops, position);
    // The wolves of the player go at what it struck
    if rallies {
        super::companions::rally(world.mobs, &player.name, id);
    }
    if let Some(damage) = sweep {
        let forward = input.camera.forward().as_vec3();
        sweep_around(player, id, position, forward, damage, world, rng);
        sweep_foes(
            player,
            input,
            swing,
            (None, position),
            world.foes,
            world.blows,
        );
    }
}

/// Puts one `item` into the inventory of `player`, or into `drops` without room.
/// Puts one `fuel` into the furnace of a furnace minecart, by a player at `from`: it burns
/// `FURNACE_FUEL_FACTOR` times as long as in a furnace, up to `MAX_FURNACE_FUEL`, and the
/// minecart pushes itself away from the player.
fn stoke(mob: &mut ServerMob, from: Vec3, fuel: ItemId) {
    use shared::world::rails::{FURNACE_FUEL_FACTOR, MAX_FURNACE_FUEL};
    let ticks = shared::world::fuel_ticks(fuel).unwrap_or(0) as u32 * FURNACE_FUEL_FACTOR;
    let engine = mob.cart.get_or_insert_default();
    engine.fuel = (engine.fuel + ticks).min(MAX_FURNACE_FUEL);
    let away = (mob.position - from).with_y(0.0).normalize_or_zero();
    if away != Vec3::ZERO {
        engine.way = away;
    }
}

fn give(player: &mut Player, item: ItemId, drops: &mut Vec<(ItemId, u32)>) {
    let stack = ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    };
    if player.inventory.add_item_to_inventory(stack) > 0 {
        drops.push((item, 1));
    }
}

/// Fills a bucket of the hotbar slot `slot` of `player` with milk: a single bucket becomes the
/// bucket of milk, one of a stack goes into the inventory, or into `drops` without room.
fn milk(player: &mut Player, slot: u32, drops: &mut Vec<(ItemId, u32)>) {
    let Some(stack) = player.inventory.inner.get(&slot).copied() else {
        return;
    };
    let milk = ItemStack {
        item_id: ItemId::MilkBucket,
        item_type: ItemId::MilkBucket.get_default_type(),
        nb: 1,
    };
    if stack.nb == 1 {
        player.inventory.inner.insert(slot, milk);
        return;
    }
    player.inventory.remove_item_from_stack(slot, 1);
    if player.inventory.add_item_to_inventory(milk) > 0 {
        drops.push((ItemId::MilkBucket, 1));
    }
}

/// The mob `id`, dead of a blow of `player`: the player beat it, its loot goes into `drops` and its
/// experience is dropped where it was, and it is taken out of the world.
fn defeat(
    player: &mut Player,
    id: MobId,
    world: &mut MobWorld,
    rng: &mut impl Rng,
    drops: &mut Vec<(ItemId, u32)>,
) {
    let Some(mob) = world.mobs.remove(&id) else {
        return;
    };
    player.beat(mob.kind);
    drops.extend(loot(&mob, rng));
    // Plunder: each level a chance of its loot once more
    let plunder = player
        .inventory
        .inner
        .get(&player.hotbar_slot)
        .map_or(0, |weapon| weapon.enchantment_level(Enchantment::Plunder));
    for _ in 0..plunder {
        if rng.gen_ratio(PLUNDER_PER_LEVEL, 100) {
            drops.extend(loot(&mob, rng));
        }
    }
    super::pack::drop_pack(world.items, &mob);
    world.items.drop_orb(mob.experience(), mob.position, rng);
    // The clients are told by the next broadcast, which no longer finds it and says it died
    world.changed.remove(&id);
    world.slain.insert(id);
}

/// The sweep of a full blow of a sword of `player` looking along `forward` on the mob `target`,
/// which was at `at`: the other mobs around it and in front of the player take `damage`. The tamed
/// animals, the villagers and the projectiles are spared.
fn sweep_around(
    player: &mut Player,
    target: MobId,
    at: Vec3,
    forward: Vec3,
    damage: u32,
    world: &mut MobWorld,
    rng: &mut impl Rng,
) {
    let swept: Vec<MobId> = world
        .mobs
        .iter()
        .filter(|(&id, mob)| {
            id != target
                && mob.hurt_ticks == 0
                && mob.owner.is_none()
                && !mob.kind.is_projectile()
                && !mob.kind.is_villager()
                && melee::in_sweep(player.position, forward, at, mob.position)
        })
        .map(|(&id, _)| id)
        .collect();
    for id in swept {
        let Some(mob) = world.mobs.get_mut(&id) else {
            continue;
        };
        let away = (mob.position - player.position)
            .with_y(0.0)
            .normalize_or_zero();
        let dies = wound(mob, player.id, damage, away * KNOCK_BACK_SPEED * 0.5);
        mob.struck = Some(Strike::Sweep);
        world.changed.insert(id);
        if dies {
            let position = mob.position;
            let mut drops = Vec::new();
            defeat(player, id, world, rng, &mut drops);
            drop_loot(world.items, drops, position);
        }
    }
}

/// The landing of a slam of the Anvil Heels of `striker` (`MovementOutcome::slammed`), its feet
/// at `at`: the creatures and the other players within `SLAM_RADIUS` of it, measured to their
/// boxes, are hurt by `SLAM_DAMAGE` and thrown back away from it as by a blow (`wound`,
/// `Player::knock_back`), each once. The players only where the world lets them fight
/// (`Duels::may_hurt`), not still invulnerable from a hit and not under a spawn shield
/// (`Player::damage_immune`); the tamed animals, the villagers,
/// the vehicles and the projectiles are spared, and a mob still invulnerable. Returns the
/// players it killed, for the mods.
pub fn slam(
    map: &mut ServerWorldMap,
    striker: PlayerId,
    at: Vec3,
    rng: &mut impl Rng,
) -> Vec<PlayerId> {
    let reaches = |hitbox: Aabb3d| {
        let near = at.clamp(hitbox.min.into(), hitbox.max.into());
        near.distance(at) <= SLAM_RADIUS
    };
    let away = |position: Vec3| (position - at).with_y(0.0).normalize_or_zero();
    let mut killed = Vec::new();
    for target in map.players.values_mut() {
        if target.id == striker
            || target.is_dead()
            || !target.game_mode.takes_damage()
            || target.invulnerable_ticks > 0
            || target.damage_immune
            || !map.duels.may_hurt(striker, target.id)
            || !reaches(Aabb3d::new(target.position, target.half_size()))
        {
            continue;
        }
        if target.hurt(SLAM_DAMAGE, DamageSource::Player(striker)) {
            target.knock_back(away(target.position), PLAYER_KNOCK_BACK);
            if target.is_dead() {
                killed.push(target.id);
            }
        }
    }
    shake_mobs(map, striker, (at, SLAM_RADIUS), SLAM_DAMAGE, rng);
    killed
}

/// The creatures within `radius` of `at`, measured to their boxes, hurt by `damage` of
/// `striker` and thrown back away from it as by a blow (`wound`), each once, by a slam or a
/// plunge: the tamed animals, the villagers, the vehicles and the projectiles are spared, and a
/// mob still invulnerable.
fn shake_mobs(
    map: &mut ServerWorldMap,
    striker: PlayerId,
    (at, radius): (Vec3, f32),
    damage: u32,
    rng: &mut impl Rng,
) {
    let reaches = |hitbox: Aabb3d| {
        let near = at.clamp(hitbox.min.into(), hitbox.max.into());
        near.distance(at) <= radius
    };
    let struck: Vec<MobId> = map
        .mobs
        .iter()
        .filter(|(_, mob)| {
            mob.hurt_ticks == 0
                && mob.owner.is_none()
                && !mob.kind.is_projectile()
                && !mob.kind.is_villager()
                && !mob.kind.is_vehicle()
                && reaches(Aabb3d::new(
                    mob.position,
                    Vec3::new(mob.width, mob.height, mob.depth) / 2.0,
                ))
        })
        .map(|(&id, _)| id)
        .collect();
    for id in struck {
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        let push = (mob.position - at).with_y(0.0).normalize_or_zero() * KNOCK_BACK_SPEED;
        map.changed_mobs.insert(id);
        if !wound(mob, striker, damage, push) {
            continue;
        }
        let Some(mob) = map.mobs.remove(&id) else {
            continue;
        };
        if let Some(player) = map.players.get_mut(&striker) {
            player.beat(mob.kind);
        }
        drop_loot(&mut map.dropped_items, loot(&mob, rng), mob.position);
        map.dropped_items
            .drop_orb(mob.experience(), mob.position, rng);
        map.changed_mobs.remove(&id);
        map.slain_mobs.insert(id);
    }
}

/// The landing of a plunge (`MovementOutcome::plunged`) of the striker of `blow` (`plunge_blow`),
/// its feet at `at`: each other player within `fencing::PLUNGE_RADIUS` of it, measured to its
/// box, takes the blow (`land`), which no guard parries perfectly, and the creatures within it are
/// hurt by its damage and thrown back (`shake_mobs`). Returns what it did to each player, for
/// the players near.
pub fn plunge(
    map: &mut ServerWorldMap,
    blow: &PlayerBlow,
    at: Vec3,
    rng: &mut impl Rng,
) -> Vec<PlayerStruck> {
    let radius = blow
        .swing
        .and_then(|swing| swing.blow.radius())
        .unwrap_or(fencing::PLUNGE_RADIUS);
    let reaches = |player: &Player| {
        let hitbox = Aabb3d::new(player.position, player.half_size());
        let near = at.clamp(hitbox.min.into(), hitbox.max.into());
        near.distance(at) <= radius
    };
    let shaken: Vec<PlayerId> = map
        .players
        .values()
        .filter(|player| player.id != blow.striker && reaches(player))
        .map(|player| player.id)
        .collect();
    let mut struck = Vec::new();
    for id in shaken {
        let [Some(striker), Some(target)] = map.players.get_disjoint_mut([&blow.striker, &id])
        else {
            continue;
        };
        let blow = PlayerBlow {
            target: id,
            ..blow.clone()
        };
        if let Some(kind) = land(&blow, striker, target, &map.duels) {
            struck.push(PlayerStruck {
                striker: blow.striker,
                target: id,
                kind,
                at: target.position,
            });
        }
    }
    shake_mobs(map, blow.striker, (at, radius), blow.damage, rng);
    struck
}

/// How far past the box of a slider a player is swept by it, in blocks.
const SWEEP_REACH: f32 = 0.3;

/// The sweeps of the players sliding under crossing blades (`fencing::Blow::Sweep`): a slider
/// whose slide has not swept anyone yet sweeps the first other player its box, grown by
/// `SWEEP_REACH`, runs into, going toward it: `fencing::SWEEP_DAMAGE`, lifted off its feet
/// and stunned, as a blow (`land`). Once a slide. Returns what each sweep did, for the players
/// near.
pub fn sweep_sliders(map: &mut ServerWorldMap) -> Vec<PlayerStruck> {
    for player in map.players.values_mut() {
        player.swept &= player.footwork.sliding;
    }
    let sliders: Vec<PlayerId> = map
        .players
        .values()
        .filter(|player| {
            player.footwork.sliding
                && !player.swept
                && !player.is_dead()
                && player.combat == CombatStyle::Crossed
        })
        .map(|player| player.id)
        .collect();
    let mut struck = Vec::new();
    for id in sliders {
        let Some(slider) = map.players.get(&id) else {
            continue;
        };
        let reach = Aabb3d::new(slider.position, slider.half_size() + SWEEP_REACH);
        let pace = slider.pace;
        let frame = slider.gravity;
        let met = map
            .players
            .values()
            .filter(|other| other.id != id && !other.is_dead())
            .filter(|other| Aabb3d::new(other.position, other.half_size()).intersects(&reach))
            .filter(|other| {
                let toward = frame.to_local(other.position - slider.position).xz();
                pace.dot(toward) > 0.0
            })
            .map(|other| other.id)
            .min_by_key(|&other| other);
        let Some(target) = met else {
            continue;
        };
        let [Some(slider), Some(other)] = map.players.get_disjoint_mut([&id, &target]) else {
            continue;
        };
        let away = frame
            .to_world(Vec3::new(pace.x, 0.0, pace.y))
            .normalize_or_zero();
        let blow = PlayerBlow {
            striker: id,
            target,
            damage: fencing::SWEEP_DAMAGE,
            away,
            strength: PLAYER_KNOCK_BACK * fencing::Blow::Sweep.knock_back().0,
            breaks_shields: false,
            critical: false,
            swing: Some(Swing {
                blow: fencing::Blow::Sweep,
                aerial: false,
            }),
            slot: slider.hotbar_slot,
            held: None,
            life_steal: 0,
            momentum: false,
            swept: false,
        };
        let Some(kind) = land(&blow, slider, other, &map.duels) else {
            continue;
        };
        // A sweep dodged or shielded is not spent
        if !matches!(kind, StruckKind::Dodged | StruckKind::Shielded) {
            slider.swept = true;
        }
        struck.push(PlayerStruck {
            striker: id,
            target,
            kind,
            at: other.position,
        });
    }
    struck
}

/// The way a gust blown from `eye` along `look` (a unit vector) throws what fills the box from
/// `min` to `max`, if the box reaches into its cone (`GUST_RANGE` long, `GUST_CONE_DEGREES`
/// wide): away from the eye, through the middle of the box. The box is reached by its point
/// nearest the axis of the cone, at the depth of its middle, so that a creature low on the
/// ground before the player is.
fn gust_reaches(eye: Vec3, look: Vec3, min: Vec3, max: Vec3) -> Option<Vec3> {
    let middle = (min + max) / 2.0;
    let depth = (middle - eye).dot(look).clamp(0.0, GUST_RANGE);
    let near = (eye + look * depth).clamp(min, max);
    let to = near - eye;
    let distance = to.length();
    let half_angle = (GUST_CONE_DEGREES / 2.0).to_radians();
    let within =
        distance <= 1e-3 || distance <= GUST_RANGE && to.dot(look) >= distance * half_angle.cos();
    within.then(|| (middle - eye).try_normalize().unwrap_or(look))
}

/// The velocity a gust gives what it throws `away`, `up` its up: `GUST_PUSH` away, but never
/// down into the ground, and `GUST_LIFT` up, so that it leaves the ground.
fn gust_push(away: Vec3, up: Vec3) -> Vec3 {
    let push = away * GUST_PUSH;
    push + up * (GUST_LIFT - push.dot(up).min(0.0))
}

/// A gust of the Gust Bellows of `striker` (`MovementOutcome::gusted`), blown from its eyes at
/// `eye` along `look`: the creatures, the other players and the dropped items in its cone
/// (`gust_reaches`) are thrown away and lifted (`gust_push`), and hurt by nothing.
/// The players only where the world lets them fight (`Duels::may_hurt`), and not those the
/// damage spares (Creative) or a spawn shield covers (`Player::damage_immune`); the projectiles
/// and the vehicles are left, and a boss or a mob a mod pinned does not move, as under a blow.
pub fn gust(map: &mut ServerWorldMap, striker: PlayerId, eye: Vec3, look: Vec3) {
    let Some(look) = look.try_normalize() else {
        return;
    };
    for target in map.players.values_mut() {
        if target.id == striker
            || target.is_dead()
            || !target.game_mode.takes_damage()
            || target.damage_immune
            || !map.duels.may_hurt(striker, target.id)
        {
            continue;
        }
        let half = target.half_size();
        let (min, max) = (target.position - half, target.position + half);
        if let Some(away) = gust_reaches(eye, look, min, max) {
            target.launch(gust_push(away, target.gravity.up()));
        }
    }
    for (&id, mob) in map.mobs.iter_mut() {
        if mob.kind.is_projectile() || mob.kind.is_vehicle() || mob.kind.is_boss() || mob.pinned {
            continue;
        }
        let half = Vec3::new(mob.width, mob.height, mob.depth) / 2.0;
        let Some(away) = gust_reaches(eye, look, mob.position - half, mob.position + half) else {
            continue;
        };
        mob.velocity = gust_push(away, Vec3::Y);
        mob.on_ground = false;
        map.changed_mobs.insert(id);
    }
    for id in map.dropped_items.ids() {
        let reached = map
            .dropped_items
            .get(id)
            .and_then(|item| gust_reaches(eye, look, item.position, item.position));
        if let (Some(away), Some(item)) = (reached, map.dropped_items.get_mut(id)) {
            item.velocity = gust_push(away, Vec3::Y);
            item.on_ground = false;
        }
    }
}

/// The points of health a blow that lands with the Thornwarden's blade gives back.
pub const DRAINED_HEALTH: u32 = 1;

/// Whether a blow struck with `item` gives health back: the Thornwarden's blade
/// (`mob::guardians`), an item of the files.
pub fn drinks_blood(item: ItemId) -> bool {
    shared::content::content().item_named("thornblade") == Some(item)
}

/// The player `striker` takes `damage` points of health from `mob`, which may be hurt
/// (`ServerMob::hurt_ticks`), and throws it back at the horizontal velocity `push`: a hostile,
/// a giant or a grown animal that strikes back turns on the striker, another flees from it. A
/// stunned behemoth takes it twice (`giants::blow_on`). Returns whether the mob dies: a boss, a
/// guardian or a giant is ended by its own system (`boss::step`, `guardians::step`, `giants::giants_system`), which drops
/// what it leaves.
pub fn wound(mob: &mut ServerMob, striker: PlayerId, damage: u32, push: Vec3) -> bool {
    // Nothing hurts an orb of ether: a blow pushes it
    if mob.kind.is_orb() {
        super::orb::struck(mob, striker, push + Vec3::Y * KNOCK_SPEED);
        return false;
    }
    mob.damage += super::giants::blow_on(mob, damage);
    mob.hurt_ticks = MOB_INVULNERABILITY_TICKS;
    // A plain blow, unless the striker says otherwise
    mob.struck = None;
    // A boss is not moved by a blow, nor a giant, nor a mob a mod pinned (`mobs.pin`)
    if !mob.kind.is_boss() && !mob.kind.is_giant() && !mob.pinned {
        mob.velocity = push + Vec3::Y * KNOCK_SPEED;
        mob.on_ground = false;
    }
    if mob.kind.is_hostile() || mob.kind.is_giant() || mob.kind.strikes_back() && !mob.is_young() {
        // A giant does not run away: it fights the striker (`giants`)
        super::hostile::provoke(mob, striker);
    } else {
        mob.action = MobAction::Flee;
        mob.action_ticks = FLEE_TICKS;
        mob.target = MobTarget::Player(striker);
    }
    mob.damage >= mob.max_health() && !mob.kind.is_unique() && !mob.kind.is_giant()
}

/// Drops `drops` where a mob was.
pub fn drop_loot(items: &mut DroppedItems, drops: Vec<(ItemId, u32)>, position: Vec3) {
    if items.off {
        return;
    }
    for (item_id, nb) in drops {
        let stack = ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        };
        items.spawn(DroppedItem::new(stack, position, Vec3::Y * KNOCK_SPEED));
    }
}

/// What `mob` drops when it dies: the loot of its kind (`kind_loot`), as many times as the strength
/// of its depth tier, the rest of which is a chance of one time more; and in the deep tiers
/// sometimes a treasure.
pub fn loot(mob: &ServerMob, rng: &mut impl Rng) -> Vec<(ItemId, u32)> {
    let mut drops = kind_loot(mob, rng);
    // What it wore: its lead, its armour, its chest
    if mob.leash.is_some() {
        drops.push((ItemId::Lead, 1));
    }
    if let Some(armour) = mob.horse_armour {
        drops.push((armour, 1));
    }
    // A Snatchling's pack is what it stole (`bestiary::snatch`), dropped with the packs
    if mob.pack.is_some() && mob.kind != MobKind::Snatchling {
        drops.push((ItemId::Chest, 1));
    }
    let Some(tier) = mob.tier else {
        return drops;
    };
    for _ in 1..tier_times(tier, rng) {
        drops.extend(kind_loot(mob, rng));
    }
    match tier {
        DepthTier::Caves => {}
        DepthTier::Depths => {
            if rng.gen_ratio(1, 8) {
                drops.push((ItemId::IronIngot, 1));
            }
        }
        DepthTier::Furnace => {
            if rng.gen_ratio(1, 6) {
                drops.push((ItemId::GoldIngot, 1));
            }
            if rng.gen_ratio(1, 20) {
                drops.push((ItemId::Diamond, 1));
            }
        }
    }
    drops
}

/// How many times what happens once in the caves happens in `tier`: once per 100 % of its
/// strength, the rest being the chance of one time more.
pub fn tier_times(tier: DepthTier, rng: &mut impl Rng) -> u32 {
    let strength = tier.strength();
    strength / 100 + u32::from(rng.gen_range(0..100) < strength % 100)
}

/// What a mob of the kind of `mob` drops (`MobKind::loot`): nothing when it is young.
fn kind_loot(mob: &ServerMob, rng: &mut impl Rng) -> Vec<(ItemId, u32)> {
    if mob.is_young() {
        return vec![];
    }
    let state = LootState {
        sheared: mob.sheared,
        saddled: mob.saddled,
    };
    roll_loot(mob.kind.loot(), state, rng)
}

/// How far the eye a client tells may be from where the server has the player's, in blocks:
/// the camera of a client follows the stance of the body as it is drawn (sneaking, sliding) and
/// the smoothing of its position. An eye told farther is taken that far along: no blow reaches
/// past an eye moved forward.
pub const EYE_LEEWAY: f32 = 0.5;

/// The ray of the eyes of a player, and how far along it the player reaches: its reach
/// (`melee::reach`), and not past the first block.
struct Reach {
    origin: Vec3,
    direction: Vec3,
    inverse: Vec3,
    reach: f32,
    block: f32,
}

impl Reach {
    /// The ray of `player` holding `held`, along the look its input tells: from its eyes where
    /// the server has them, moved toward the camera its input tells by `EYE_LEEWAY` at most in
    /// first person, and from its middle in third person; none for a camera that is no place.
    fn of(
        player: &Player,
        input: &PlayerFrameInput,
        held: Option<ItemId>,
        chunks: &ChunkMap,
    ) -> Option<Self> {
        let told = input.camera.translation;
        if !told.is_finite() {
            return None;
        }
        let origin = match input.view_mode {
            ViewMode::FirstPerson => {
                let eyes = player.eye_position();
                eyes + (told - eyes).clamp_length_max(EYE_LEEWAY)
            }
            ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player.position,
        };
        let direction = input.camera.forward().as_vec3();
        let mut reach = Self {
            origin,
            direction,
            inverse: 1.0 / direction,
            reach: melee::reach(held),
            block: f32::INFINITY,
        };
        let camera = Transform {
            translation: origin,
            ..input.camera
        };
        reach.block = aim(chunks, &camera, &player.position, input.view_mode, None)
            .and_then(|target| reach.distance(&target.bbox))
            .unwrap_or(f32::INFINITY);
        Some(reach)
    }

    fn distance(&self, hitbox: &Aabb3d) -> Option<f32> {
        aabb_ray_hit(hitbox, &self.origin, &self.direction, &self.inverse)
            .map(|(hit, _)| hit.distance(self.origin))
    }

    /// How far along the ray `hitbox` is met, if it is within reach and before the block.
    fn hit(&self, hitbox: &Aabb3d) -> Option<f32> {
        self.distance(hitbox)
            .filter(|&d| d <= self.reach && d < self.block)
    }

    /// Whether nothing solid stands between the eye and the present box of a player struck
    /// where it was seen: no blow lands on a player already gone behind a wall. The only test of
    /// a blow at present; how far the player went since is not one.
    fn in_sight(&self, present: &Aabb3d, chunks: &ChunkMap) -> bool {
        let (centre, half) = (
            Vec3::from(present.center()),
            Vec3::from(present.half_size()),
        );
        let nearest = self.origin.clamp(centre - half, centre + half);
        line_of_sight(chunks, self.origin, centre) || line_of_sight(chunks, self.origin, nearest)
    }
}

/// The nearest mob the player aims at, within its reach and before any block, and how far: in
/// the box it had where the player saw it (`Rewind`), the geometry favouring the striker, but
/// only with nothing solid between them now (`Reach::in_sight`), as a player struck.
///
/// The box of a mob farther now than its reach, the most a box judged in the past lies from the
/// present one (`rewind::max_drift`) and the largest half a box had (`widest_mob`) is not
/// looked up, and the line of sight is walked only to a box the ray meets: of the thousands of
/// mobs of a world, a blow meets none of them, and the walks to each of them took 776 ms a
/// tick for twenty players among 2000 mobs, 2.7 ms now (`bench_combat_aim`).
fn aimed_mob(player: &Player, reach: &Reach, world: &MobWorld) -> Option<(MobId, f32)> {
    let (drift, widest) = world.rewind.history.map_or((0.0, 0.0), |history| {
        (
            super::rewind::max_drift(world.rewind.cap_ticks),
            history.widest_mob(),
        )
    });
    world
        .mobs
        .iter()
        .filter(|(_, mob)| !mob.kind.is_projectile())
        // Not the mount it rides
        .filter(|(id, _)| player.riding.is_none_or(|riding| riding.mob != **id))
        .filter(|(_, mob)| {
            let half = super::rewind::mob_half(mob).length().max(widest);
            // and a block to spare for the rounding
            let farthest = reach.reach + drift + half + 1.0;
            mob.position.distance_squared(reach.origin) <= farthest * farthest
        })
        .filter_map(|(id, mob)| {
            let present = Aabb3d::new(mob.position, super::rewind::mob_half(mob));
            let seen = world.rewind.mob_box(*id, mob);
            let distance = reach.hit(&seen)?;
            // The line of sight walked only for a box the ray meets
            let rewound = seen.min != present.min || seen.max != present.max;
            if rewound && !reach.in_sight(&present, world.chunks) {
                return None;
            }
            Some((*id, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::players::game_mode::{DeathCause, INVULNERABILITY_TICKS};
    use shared::world::ItemType;

    const AHEAD: Vec3 = Vec3::new(0.5, 0.5, -2.0);

    /// A player at the origin looking north, at a mob two blocks ahead, `held` in its first slot.
    fn fighter(id: u64, held: Option<ItemId>) -> Player {
        let camera = Transform::from_translation(Vec3::splat(0.5));
        let mut player = Player::new(id, "tester".into(), Vec3::splat(0.5), camera);
        if let Some(item_id) = held {
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(0, stack);
        }
        player
    }

    /// `aimed_mob` as it was first written: the box of every mob looked up.
    fn aimed_by_every_mob(
        player: &Player,
        reach: &Reach,
        world: &MobWorld,
    ) -> Option<(MobId, f32)> {
        world
            .mobs
            .iter()
            .filter(|(_, mob)| !mob.kind.is_projectile())
            .filter(|(id, _)| player.riding.is_none_or(|riding| riding.mob != **id))
            .filter_map(|(id, mob)| {
                let present = Aabb3d::new(mob.position, super::super::rewind::mob_half(mob));
                let seen = world.rewind.mob_box(*id, mob);
                let rewound = seen.min != present.min || seen.max != present.max;
                if rewound && !reach.in_sight(&present, world.chunks) {
                    return None;
                }
                Some((*id, reach.hit(&seen)?))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    #[test]
    fn a_mob_that_ran_far_since_the_striker_saw_it_is_struck_where_it_was_seen() {
        use super::super::rewind::WorldHistory;
        let mut rng = StdRng::seed_from_u64(7);
        let player = fighter(1, None);
        let eye = player.eye_position();
        // The fastest a mob may go between two ticks of the world without a teleport, nearly
        let speed = 4.0;
        // One ran straight ahead from right in front of the player, the others anywhere around
        let mut mobs: HashMap<MobId, (ServerMob, Vec3)> = HashMap::new();
        mobs.insert(
            0,
            (
                ServerMob::new(MobKind::Cow, eye + Vec3::NEG_Z * 2.0),
                Vec3::NEG_Z * speed,
            ),
        );
        for id in 1..64 {
            let at = eye + Vec3::new(rng.gen_range(-24.0..24.0), 0.0, rng.gen_range(-24.0..24.0));
            let heading = Vec3::new(rng.gen_range(-1.0..1.0), 0.0, rng.gen_range(-1.0..1.0));
            mobs.insert(
                id,
                (
                    ServerMob::new(MobKind::Cow, at),
                    heading.normalize_or_zero() * speed,
                ),
            );
        }
        let mut history = WorldHistory::default();
        let mut world_mobs: HashMap<MobId, ServerMob> = HashMap::new();
        let last_world_tick = 12;
        for tick in (0..=last_world_tick).step_by(3) {
            world_mobs = mobs
                .iter()
                .map(|(&id, (mob, velocity))| {
                    let mut mob = mob.clone();
                    mob.position += *velocity * (tick / 3) as f32;
                    (id, mob)
                })
                .collect();
            history.record_mobs(
                tick,
                world_mobs.iter().map(|(&id, mob)| (id, mob)),
                &world_mobs,
            );
        }
        history.record(last_world_tick, [&player]);
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, Vec3::ZERO));
        arena.mobs = world_mobs;
        let now = last_world_tick as f64 + 1.0;
        let mut struck_far = false;
        let cap_ticks = super::super::rewind::rewind_cap_ticks(None, 0);
        for back in 0..=cap_ticks as u32 {
            for turn in 0..8 {
                let look = Quat::from_rotation_y(turn as f32 * std::f32::consts::FRAC_PI_4);
                let input = PlayerFrameInput {
                    camera: Transform::from_translation(eye).with_rotation(look),
                    ..Default::default()
                };
                let world = MobWorld {
                    mobs: &mut arena.mobs,
                    changed: &mut arena.changed,
                    slain: &mut arena.slain,
                    items: &mut arena.items,
                    chunks: &mut arena.chunks,
                    recharges: &mut arena.recharges,
                    feed_waits: &mut arena.feed_waits,
                    trades: &mut arena.trades,
                    foes: &arena.foes,
                    blows: &mut arena.blows,
                    scripted: &arena.scripted,
                    scripted_uses: &mut arena.scripted_uses,
                    shockwaves: &mut arena.shockwaves,
                    shots: &mut arena.shots,
                    reports: &mut arena.reports,
                    rewind: Rewind {
                        history: Some(&history),
                        seen: Some(now - f64::from(back)),
                        cap_ticks,
                    },
                };
                let reach = Reach::of(&player, &input, None, world.chunks).unwrap();
                let aimed = aimed_mob(&player, &reach, &world);
                assert_eq!(aimed, aimed_by_every_mob(&player, &reach, &world));
                struck_far |= aimed.is_some_and(|(id, _)| {
                    world.mobs[&id].position.distance(reach.origin) > reach.reach * 2.0
                });
            }
        }
        assert!(struck_far, "a mob far now was struck where it was seen");
    }

    /// The mobs, what they dropped, and what changes them.
    struct Arena {
        mobs: HashMap<MobId, ServerMob>,
        items: DroppedItems,
        chunks: ChunkMap,
        changed: HashSet<MobId>,
        slain: HashSet<MobId>,
        recharges: Recharges,
        feed_waits: BlowWaits,
        trades: Trades,
        foes: Vec<Foe>,
        blows: Vec<PlayerBlow>,
        scripted: Vec<MobKind>,
        scripted_uses: Vec<(PlayerId, MobId)>,
        shockwaves: Vec<(PlayerBlow, Vec3)>,
        shots: Vec<ServerMob>,
        reports: Vec<(PlayerId, shared::messages::LangText)>,
        rng: StdRng,
        /// The boxes of the mobs kept, and the tick the striker draws them at.
        history: Option<super::super::rewind::WorldHistory>,
        seen: Option<f64>,
    }

    impl Arena {
        fn with(mob: ServerMob) -> Self {
            Self {
                mobs: HashMap::from([(7, mob)]),
                items: DroppedItems::default(),
                chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
                changed: HashSet::new(),
                slain: HashSet::new(),
                recharges: Recharges::new(),
                feed_waits: BlowWaits::new(),
                trades: Trades::default(),
                foes: Vec::new(),
                blows: Vec::new(),
                scripted: Vec::new(),
                scripted_uses: Vec::new(),
                shockwaves: Vec::new(),
                shots: Vec::new(),
                reports: Vec::new(),
                rng: StdRng::seed_from_u64(1),
                history: None,
                seen: None,
            }
        }

        /// One tick of `player`, `action` pressed or not; the mobs' invulnerability counts down
        /// as `step_mobs` does.
        fn tick(&mut self, player: &mut Player, action: &NetworkAction, pressed: bool) {
            let input = PlayerFrameInput {
                delta_ms: 50,
                inputs: pressed.then(|| action.clone()).into_iter().collect(),
                camera: player.camera_transform,
                ..Default::default()
            };
            let mut world = MobWorld {
                mobs: &mut self.mobs,
                changed: &mut self.changed,
                slain: &mut self.slain,
                items: &mut self.items,
                chunks: &mut self.chunks,
                recharges: &mut self.recharges,
                feed_waits: &mut self.feed_waits,
                trades: &mut self.trades,
                foes: &self.foes,
                blows: &mut self.blows,
                scripted: &self.scripted,
                scripted_uses: &mut self.scripted_uses,
                shockwaves: &mut self.shockwaves,
                shots: &mut self.shots,
                reports: &mut self.reports,
                rewind: Rewind {
                    history: self.history.as_ref(),
                    seen: self.seen,
                    cap_ticks: super::super::rewind::rewind_cap_ticks(None, 0),
                },
            };
            let aim = Aim::of(player, &input, &world);
            interact(player, &input, &aim, &mut world, &mut self.rng);
            // The fencing steps as the move of the input begins (`movement::start_move`)
            let stepped = fencing::step_player(player, &input, world.chunks).swing;
            strike(player, &input, &aim, stepped, &mut world, &mut self.rng);
            for mob in self.mobs.values_mut() {
                mob.hurt_ticks = mob.hurt_ticks.saturating_sub(1);
            }
        }

        /// `clicks` clicks of `action` by `player`, each held a tick then released long enough
        /// for the mob's invulnerability to end.
        fn click(&mut self, player: &mut Player, action: NetworkAction, clicks: u32) {
            for _ in 0..clicks {
                self.tick(player, &action, true);
                for _ in 0..MOB_INVULNERABILITY_TICKS {
                    self.tick(player, &action, false);
                }
            }
        }

        fn dropped(&self) -> Vec<ItemId> {
            self.items
                .to_saved()
                .iter()
                .map(|i| i.stack.item_id)
                .collect()
        }
    }

    /// A player at the origin looking north (`fighter`), another two blocks ahead, and a cow
    /// behind them, out of the way.
    struct Duel {
        arena: Arena,
        striker: Player,
        target: Player,
        duels: Duels,
        /// The boxes of the target kept, and the tick the striker draws it at.
        history: super::super::rewind::WorldHistory,
        seen: Option<f64>,
    }

    impl Duel {
        fn new(held: Option<ItemId>) -> Self {
            let mut target = Player::new(2, "target".into(), AHEAD, Transform::default());
            target.on_ground = true;
            Self {
                arena: Arena::with(ServerMob::new(MobKind::Cow, Vec3::new(0.5, 0.5, 6.0))),
                striker: fighter(1, held),
                target,
                duels: Duels::default(),
                history: Default::default(),
                seen: None,
            }
        }

        /// One tick of the striker, the left button pressed or not: its blows land on the
        /// target, whose invulnerability then counts down. Returns whether the target died.
        fn tick(&mut self, pressed: bool) -> bool {
            let input = PlayerFrameInput {
                inputs: [NetworkAction::LeftClick].into_iter().collect(),
                remote_tick: self.seen,
                ..Default::default()
            };
            let rewind = (
                &self.history,
                super::super::rewind::rewind_cap_ticks(None, 0),
            );
            self.arena.foes = foes([&self.target], self.striker.id, &input, rewind, true);
            self.arena
                .tick(&mut self.striker, &NetworkAction::LeftClick, pressed);
            let mut died = false;
            for blow in std::mem::take(&mut self.arena.blows) {
                died |= land(&blow, &mut self.striker, &mut self.target, &self.duels)
                    == Some(StruckKind::Kill);
            }
            self.target.tick_damage_timers();
            died
        }
    }

    #[test]
    fn a_blow_on_a_player_hurts_it_and_throws_it_back_while_pvp_is_on() {
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.tick(true);
        let damage = ItemId::IronSword.attack_damage();
        assert_eq!(duel.target.health, MAX_HEALTH - damage);
        assert!(duel.target.velocity.z < 0.0, "thrown away from the striker");
        assert_eq!(duel.striker.exhaustion, BLOW_EXHAUSTION);
        assert_eq!(
            duel.striker.inventory.inner[&0].item_type,
            ItemType::Tool { wear: 1 }
        );
        // The player before it took the blow, not the cow behind
        assert_eq!(duel.arena.mobs[&7].damage, 0);
    }

    /// The target stood two blocks ahead of the striker for the ticks 10 to 12, then went
    /// `aside` blocks east, a block a real-time tick at most (faster is a teleport); the striker
    /// draws it at tick 12.
    fn moved_aside(aside: f32) -> Duel {
        let mut duel = Duel::new(Some(ItemId::IronSword));
        for tick in 10..13 {
            duel.history.record(tick, [&duel.target]);
        }
        let start = duel.target.position.x;
        let steps = aside.ceil() as u64;
        for step in 1..steps {
            duel.target.position.x = start + aside * step as f32 / steps as f32;
            duel.history.record(12 + step, [&duel.target]);
        }
        duel.target.position.x = start + aside;
        duel.seen = Some(12.0);
        duel
    }

    #[test]
    fn a_blow_on_a_player_is_judged_where_the_striker_saw_it_unless_a_wall_stands_between() {
        // Struck where it was seen, a block and a half from where it is
        let mut duel = moved_aside(1.5);
        duel.tick(true);
        assert!(duel.target.health < MAX_HEALTH);
        // Without the time seen, the blow is judged at present, and misses
        let mut duel = moved_aside(1.5);
        duel.seen = None;
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH);
        // Gone out of reach since: struck all the same, the striker's screen is the judge
        let mut duel = moved_aside(5.0);
        duel.tick(true);
        assert!(duel.target.health < MAX_HEALTH);
        // Gone behind a wall since, which the blow where it was seen does not cross
        let mut duel = moved_aside(1.5);
        duel.arena.chunks.fill_box(
            IVec3::new(1, -1, -2),
            IVec3::new(1, 2, -1),
            shared::world::BlockId::Stone,
        );
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH);
    }

    /// A pig two blocks ahead of the striker at the ticks of the world 9 and 12, then a block and
    /// a half east at 15, a wall between it and the striker or not; the present is tick 16.
    fn pig_gone_aside(wall: bool) -> Arena {
        let mut arena = Arena::with(ServerMob::new(MobKind::Pig, AHEAD));
        let mut history = super::super::rewind::WorldHistory::default();
        for tick in [9, 12, 15] {
            if tick == 15 {
                arena.mobs.get_mut(&7).unwrap().position.x += 1.5;
            }
            let mobs = &arena.mobs;
            history.record_mobs(tick, mobs.iter().map(|(&id, mob)| (id, mob)), mobs);
        }
        history.record(15, []);
        arena.history = Some(history);
        if wall {
            arena.chunks.fill_box(
                IVec3::new(1, -1, -2),
                IVec3::new(1, 2, -1),
                shared::world::BlockId::Stone,
            );
        }
        arena
    }

    #[test]
    fn a_blow_on_a_mob_is_judged_where_the_striker_saw_it_at_the_sub_tick_of_its_click() {
        let hurt = |seen: Option<f64>, wall: bool| {
            let mut arena = pig_gone_aside(wall);
            arena.seen = seen;
            let mut player = fighter(1, Some(ItemId::IronSword));
            arena.tick(&mut player, &NetworkAction::LeftClick, true);
            arena.slain.contains(&7) || arena.mobs[&7].damage > 0
        };
        // Drawn where it stood: struck, though it went aside since
        assert!(hurt(Some(12.0), false));
        // A click half a tick into the step after 12 (`action_remote_tick`): still there
        assert!(hurt(Some(12.0 + 128.0 / 256.0), false));
        // Drawn most of the way aside, or at present: missed
        assert!(!hurt(Some(14.5), false));
        assert!(!hurt(None, false));
        // Gone behind a wall since: the blow does not cross it
        assert!(!hurt(Some(12.0), true));
    }

    #[test]
    fn a_blow_on_a_player_tells_what_it_did() {
        let mut striker = fighter(1, Some(ItemId::IronSword));
        let mut target = Player::new(2, "target".into(), AHEAD, Transform::default());
        let blow = |critical, damage| PlayerBlow {
            striker: 1,
            target: 2,
            damage,
            away: Vec3::NEG_Z,
            strength: 1.0,
            breaks_shields: false,
            critical,
            swing: None,
            slot: 0,
            held: Some(ItemId::IronSword),
            life_steal: 0,
            momentum: false,
            swept: false,
        };
        let duels = Duels::default();
        assert_eq!(
            land(&blow(false, 2), &mut striker, &mut target, &duels),
            Some(StruckKind::Plain)
        );
        // Untouchable for a while after a hit
        assert_eq!(
            land(&blow(true, 2), &mut striker, &mut target, &duels),
            None
        );
        target.invulnerable_ticks = 0;
        assert_eq!(
            land(&blow(true, 2), &mut striker, &mut target, &duels),
            Some(StruckKind::Critical)
        );
        target.invulnerable_ticks = 0;
        assert_eq!(
            land(&blow(false, MAX_HEALTH), &mut striker, &mut target, &duels),
            Some(StruckKind::Kill)
        );
    }

    /// A blow is aimed from the striker's eyes where the server has them: the camera an input
    /// tells is taken at most `EYE_LEEWAY` (half a block) away from them.
    #[test]
    fn an_eye_told_more_than_half_a_block_away_is_taken_half_a_block_along() {
        let eyes = fighter(1, None).eye_position();
        // The target's front 4.1 blocks ahead of the eyes, out of reach, and a camera told two
        // blocks ahead of them, which would reach it
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.target.position.z = eyes.z - 4.1 - 0.4;
        duel.striker.camera_transform = Transform::from_translation(eyes - Vec3::Z * 2.0);
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH, "the spoofed eye was taken");
        // 3.3 blocks ahead, the eyes told 0.4 blocks ahead of where they are reach it
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.target.position.z = eyes.z - 3.3 - 0.4;
        duel.striker.camera_transform = Transform::from_translation(eyes - Vec3::Z * 0.4);
        duel.tick(true);
        assert!(duel.target.health < MAX_HEALTH, "an eye within the leeway");
        // and those told where they are do not
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.target.position.z = eyes.z - 3.3 - 0.4;
        duel.striker.camera_transform = Transform::from_translation(eyes);
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH);
    }

    /// A blow on a player dodging (or just up from a tech) under crossing blades, or under a
    /// spawn shield (`Player::damage_immune`), does nothing to it, not even a push: the players
    /// near are told it was dodged, or shielded.
    #[test]
    fn a_blow_on_a_player_dodging_or_shielded_is_told_and_does_nothing() {
        let mut striker = fighter(1, Some(ItemId::IronSword));
        let mut target = Player::new(2, "target".into(), AHEAD, Transform::default());
        let blow = |swing| PlayerBlow {
            striker: 1,
            target: 2,
            damage: 4,
            away: Vec3::NEG_Z,
            strength: PLAYER_KNOCK_BACK,
            breaks_shields: false,
            critical: false,
            swing,
            slot: 0,
            held: Some(ItemId::IronSword),
            life_steal: 0,
            momentum: false,
            swept: false,
        };
        let crossed = Some(Swing {
            blow: Blow::Light,
            aerial: false,
        });
        let duels = Duels::default();
        let untouched = |target: &Player| {
            target.health == MAX_HEALTH
                && target.velocity == Vec3::ZERO
                && target.fencing.hitstun_ms == 0
                && target.chain_hits == 0
        };
        target.fencing.dodge();
        assert_eq!(
            land(&blow(crossed), &mut striker, &mut target, &duels),
            Some(StruckKind::Dodged)
        );
        assert!(untouched(&target));
        target.fencing.untouchable_ms = 0;
        target.damage_immune = true;
        for swing in [None, crossed] {
            assert_eq!(
                land(&blow(swing), &mut striker, &mut target, &duels),
                Some(StruckKind::Shielded)
            );
        }
        assert!(untouched(&target));
        // The striker's weapon is not worn by a blow that met nothing
        assert_eq!(
            striker.inventory.inner[&0].item_type,
            ItemId::IronSword.get_default_type()
        );
        // Out of them, the blow hurts and throws
        target.damage_immune = false;
        assert_eq!(
            land(&blow(crossed), &mut striker, &mut target, &duels),
            Some(StruckKind::Plain)
        );
        assert!(target.health < MAX_HEALTH);
        assert!(target.velocity.z < 0.0);
    }

    #[test]
    fn a_blow_on_a_player_does_nothing_while_pvp_is_off() {
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.duels.pvp = false;
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH);
        assert_eq!(duel.target.velocity, Vec3::ZERO);
        assert_eq!(duel.striker.exhaustion, 0.0);
    }

    /// The teams go to each player when they change, and to one who joins while some are in a
    /// team; nothing goes while none ever was.
    #[test]
    fn the_teams_are_sent_to_each_player_when_they_change() {
        let mut duels = Duels::default();
        assert!(duels.teams_to_send(&[1, 2]).is_empty());
        duels.set_team(1, Some("red".into()));
        let red = vec![(1, "red".to_string())];
        assert_eq!(
            duels.teams_to_send(&[1, 2]),
            [(1, red.clone()), (2, red.clone())]
        );
        assert!(duels.teams_to_send(&[1, 2]).is_empty());
        assert_eq!(duels.teams_to_send(&[1, 2, 3]), [(3, red)]);
        duels.set_team(1, None);
        assert_eq!(duels.teams_to_send(&[1, 3]), [(1, vec![]), (3, vec![])]);
    }

    #[test]
    fn the_players_of_a_team_do_not_hurt_each_other() {
        let mut duel = Duel::new(None);
        duel.duels.set_team(1, Some("red".into()));
        duel.duels.set_team(2, Some("red".into()));
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH, "friendly fire");
        assert_eq!(duel.duels.team(2), Some("red"));

        // Of another team, or of none, it is a foe
        duel.duels.set_team(2, Some("blue".into()));
        for _ in 0..MOB_INVULNERABILITY_TICKS {
            duel.tick(false);
        }
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH - 1);
        duel.duels.set_team(2, Some(String::new()));
        assert_eq!(duel.duels.team(2), None, "an empty name is no team");
        assert!(duel.duels.may_hurt(1, 2));
        duel.duels.set_team(1, None);
        assert_eq!(duel.duels.team(1), None);
    }

    /// `player` under the classic rules (`CombatStyle::Classic`), which the tests of today's
    /// blows pin.
    fn classic(mut player: Player) -> Player {
        player.combat = CombatStyle::Classic;
        player
    }

    #[test]
    fn a_player_hit_ignores_blows_for_ten_ticks() {
        let mut duel = Duel::new(None);
        duel.striker = classic(fighter(1, None));
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH - 1);
        // Another player's blow, the very next tick and in the ninth, lands nothing
        duel.striker = classic(fighter(3, None));
        duel.tick(true);
        for _ in 0..INVULNERABILITY_TICKS - 3 {
            duel.tick(false);
        }
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH - 1);
        // Ten ticks after the first, a fourth player's lands
        duel.striker = classic(fighter(4, None));
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH - 2);
    }

    #[test]
    fn a_player_slain_by_another_names_it_and_a_shield_parries_from_the_front() {
        let mut duel = Duel::new(Some(ItemId::IronSword));
        duel.target.health = 1;
        assert!(duel.tick(true));
        assert_eq!(duel.target.death_cause, Some(DeathCause::Slain(1)));

        // A shield raised toward the striker takes the blow
        let mut duel = Duel::new(Some(ItemId::IronSword));
        let shield = ItemStack {
            item_id: ItemId::Shield,
            item_type: ItemId::Shield.get_default_type(),
            nb: 1,
        };
        duel.target.inventory.inner.insert(0, shield);
        duel.target.camera_transform = Transform::default().looking_to(Vec3::Z, Vec3::Y);
        duel.target.shield_ms = shared::players::shield::RAISE_MS;
        duel.tick(true);
        assert_eq!(duel.target.health, MAX_HEALTH);
        assert_eq!(duel.target.parries, 1);
    }

    #[test]
    fn a_full_blow_of_a_sword_on_the_ground_sweeps_the_mob_beside_its_target_too() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        arena
            .mobs
            .insert(8, ServerMob::new(MobKind::Pig, AHEAD + Vec3::X * 1.5));
        let mut player = fighter(1, Some(ItemId::IronSword));
        player.on_ground = true;
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let damage = ItemId::IronSword.attack_damage();
        assert_eq!(arena.mobs[&7].damage, damage);
        assert_eq!(arena.mobs[&7].struck, Some(Strike::Sweep));
        assert_eq!(arena.mobs[&8].damage, melee::sweep_damage(damage));
        assert_eq!(arena.mobs[&8].struck, Some(Strike::Sweep));
    }

    #[test]
    fn a_full_blow_while_falling_is_critical_and_a_hurried_one_weak() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Drowner, AHEAD));
        let mut player = classic(fighter(1, Some(ItemId::IronAxe)));
        (player.velocity.y, player.on_ground) = (-3.0, false);
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let damage = ItemId::IronAxe.attack_damage();
        assert_eq!(arena.mobs[&7].damage, melee::blow_damage(damage, 1.0, true));
        assert_eq!(arena.mobs[&7].struck, Some(Strike::Critical));
        // Pressed again as soon as it may be hurt: a hurried blow
        for _ in 0..MOB_INVULNERABILITY_TICKS {
            arena.tick(&mut player, &NetworkAction::LeftClick, false);
        }
        let before = arena.mobs[&7].damage;
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let charge = 550.0 / 1000.0;
        assert_eq!(
            arena.mobs[&7].damage - before,
            melee::blow_damage(damage, charge, false)
        );
        assert_eq!(arena.mobs[&7].struck, None);
    }

    #[test]
    fn under_crossing_blades_a_blow_in_the_air_is_aerial_after_a_quarter_of_a_second() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Drowner, AHEAD));
        let mut player = fighter(1, Some(ItemId::IronAxe));
        (player.velocity.y, player.on_ground) = (-3.0, false);
        // A hop: 50 ms off the ground, no more than a light blow
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let damage = ItemId::IronAxe.attack_damage();
        assert_eq!(arena.mobs[&7].damage, damage);
        assert_eq!(arena.mobs[&7].struck, None);
        // Pressed again before the axe recharged: nothing, no hurried blow
        for _ in 0..MOB_INVULNERABILITY_TICKS {
            arena.tick(&mut player, &NetworkAction::LeftClick, false);
        }
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        assert_eq!(arena.mobs[&7].damage, damage);
        // Recharged, still falling: an aerial blow
        for _ in 0..MOB_INVULNERABILITY_TICKS {
            arena.tick(&mut player, &NetworkAction::LeftClick, false);
        }
        arena.mobs.get_mut(&7).unwrap().damage = 0;
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let aerial = (damage as f32 * fencing::AERIAL_FACTOR).round() as u32;
        assert!(aerial > damage);
        assert_eq!(arena.mobs[&7].damage, aerial);
        assert_eq!(arena.mobs[&7].struck, Some(Strike::Critical));
    }

    #[test]
    fn a_stumpling_parries_from_its_front_but_an_axe_knocks_its_guard_aside() {
        // Facing the player
        let mut arena = Arena::with(ServerMob::new(MobKind::Stumpling, AHEAD));
        let mut player = fighter(1, Some(ItemId::IronSword));
        arena.click(&mut player, NetworkAction::LeftClick, 1);
        assert_eq!(arena.mobs[&7].damage, 0);
        assert_eq!(arena.mobs[&7].parries, 1);

        let mut player = fighter(1, Some(ItemId::IronAxe));
        arena.click(&mut player, NetworkAction::LeftClick, 1);
        assert!(arena.mobs[&7].damage > 0);
        assert_eq!(arena.mobs[&7].guard_down, GUARD_DOWN_TICKS);

        // Turned away, it is struck by anything
        let mut turned = ServerMob::new(MobKind::Stumpling, AHEAD);
        turned.rotation = Quat::from_rotation_y(std::f32::consts::PI);
        let mut arena = Arena::with(turned);
        arena.click(
            &mut fighter(1, Some(ItemId::IronSword)),
            NetworkAction::LeftClick,
            1,
        );
        assert!(arena.mobs[&7].damage > 0);
    }

    #[test]
    fn a_weakened_player_strikes_softer_and_a_mace_throws_back_farther() {
        use shared::players::effects::EffectKind;
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let mut player = fighter(1, Some(ItemId::IronSword));
        player.give_effect(EffectKind::Weakness, 1, 10);
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        assert_eq!(arena.mobs[&7].damage, ItemId::IronSword.attack_damage() - 2);
        let sword_push = arena.mobs[&7].velocity.with_y(0.0).length();

        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        arena.tick(
            &mut fighter(1, Some(ItemId::Mace)),
            &NetworkAction::LeftClick,
            true,
        );
        assert!(arena.mobs[&7].velocity.with_y(0.0).length() > sword_push * 2.0);
    }

    #[test]
    fn a_cow_fills_a_bucket_with_milk() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let mut player = fighter(1, Some(ItemId::Bucket));
        arena.click(&mut player, NetworkAction::RightClick, 1);
        assert_eq!(player.inventory.inner[&0].item_id, ItemId::MilkBucket);
    }

    #[test]
    fn an_ember_in_flight_is_not_struck() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Ember, AHEAD));
        arena.click(&mut fighter(1, None), NetworkAction::LeftClick, 3);
        assert_eq!(arena.mobs[&7].damage, 0);
        assert_eq!(arena.mobs[&7].velocity, Vec3::ZERO);
    }

    /// What `clicks` clicks of `action` do to a sheep two blocks ahead, at the pace of the
    /// classic rules.
    fn click(action: NetworkAction, clicks: u32) -> (HashMap<MobId, ServerMob>, Vec<ItemId>) {
        let mut arena = Arena::with(ServerMob::new(MobKind::Sheep, AHEAD));
        arena.click(&mut classic(fighter(1, None)), action, clicks);
        let dropped = arena.dropped();
        (arena.mobs, dropped)
    }

    #[test]
    fn blows_hurt_a_sheep_then_kill_it_for_its_meat_and_its_wool() {
        let (mobs, items) = click(NetworkAction::LeftClick, 7);
        assert_eq!(mobs[&7].damage, 7);
        assert!(items.is_empty());
        let (mobs, items) = click(NetworkAction::LeftClick, 8);
        assert!(mobs.is_empty());
        assert_eq!(items, [ItemId::RawMutton, ItemId::Wool]);
    }

    #[test]
    fn a_mob_killed_is_told_slain_and_one_only_hurt_is_not() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Sheep, AHEAD));
        let mut player = classic(fighter(1, None));
        arena.click(&mut player, NetworkAction::LeftClick, 7);
        assert!(arena.slain.is_empty());
        arena.click(&mut player, NetworkAction::LeftClick, 1);
        assert!(arena.mobs.is_empty());
        assert_eq!(arena.slain, HashSet::from([7]));
    }

    #[test]
    fn the_wool_of_a_sheep_is_taken_once() {
        let (mobs, items) = click(NetworkAction::RightClick, 3);
        assert!(mobs[&7].sheared);
        assert_eq!(items, [ItemId::Wool]);
    }

    #[test]
    fn a_mob_hit_ignores_blows_for_ten_ticks() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let (mut first, mut second) = (fighter(1, None), fighter(2, None));
        let left = NetworkAction::LeftClick;
        arena.tick(&mut first, &left, true);
        assert_eq!(arena.mobs[&7].damage, 1);
        // Another player's blow, the very next tick and in the ninth, lands nothing
        arena.tick(&mut second, &left, true);
        for _ in 0..MOB_INVULNERABILITY_TICKS - 3 {
            arena.tick(&mut second, &left, false);
        }
        arena.tick(&mut second, &left, true);
        assert_eq!(arena.mobs[&7].damage, 1);
        // Ten ticks after the first, a third player's lands
        arena.tick(&mut fighter(3, None), &left, true);
        assert_eq!(arena.mobs[&7].damage, 2);
    }

    #[test]
    fn a_blow_knocks_the_mob_back_away_from_the_player_and_it_flees_for_five_seconds() {
        // The mob is ahead and to the right of the player, who looks at it
        let at = Vec3::new(2.5, 0.5, -2.0);
        let mut arena = Arena::with(ServerMob::new(MobKind::Pig, at));
        // A bare hand shoves under crossing blades, much farther
        let mut player = classic(fighter(3, None));
        player.camera_transform.look_at(at, Vec3::Y);
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let pig = &arena.mobs[&7];
        let away = (at - player.position).with_y(0.0).normalize();
        let push = pig.velocity.with_y(0.0);
        assert!(
            (push - away * KNOCK_BACK_SPEED).length() < 1e-4,
            "{push} not {away} x {KNOCK_BACK_SPEED}"
        );
        assert_eq!(pig.velocity.y, KNOCK_SPEED);
        assert!(!pig.on_ground);
        assert_eq!(pig.action, MobAction::Flee);
        assert!(matches!(pig.target, MobTarget::Player(3)));
        assert_eq!(pig.action_ticks, FLEE_TICKS);
        assert_eq!(FLEE_TICKS, 5 * 20);
    }

    #[test]
    fn a_hostile_hit_takes_the_player_as_its_prey_instead_of_fleeing() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Gnawer, AHEAD));
        let mut player = fighter(3, None);
        arena.tick(&mut player, &NetworkAction::LeftClick, true);
        let gnawer = &arena.mobs[&7];
        assert_eq!(gnawer.damage, 1);
        assert_ne!(gnawer.action, MobAction::Flee);
        assert!(matches!(gnawer.target, MobTarget::Player(3)));
        assert!(!gnawer.on_ground, "knocked back");
    }

    #[test]
    fn a_blow_that_lands_tires_the_player() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let mut player = fighter(1, None);
        let left = NetworkAction::LeftClick;
        arena.tick(&mut player, &left, true);
        assert_eq!(player.exhaustion, BLOW_EXHAUSTION);
        // A blow on the invulnerable cow lands nothing, and does not tire
        arena.tick(&mut player, &left, false);
        arena.tick(&mut player, &left, true);
        assert_eq!(player.exhaustion, BLOW_EXHAUSTION);
    }

    #[test]
    fn a_blow_wears_a_sword_by_one_and_a_pickaxe_by_two() {
        for (item, wear) in [(ItemId::IronSword, 1), (ItemId::IronPickaxe, 2)] {
            let mut arena = Arena::with(ServerMob::new(MobKind::Horse, AHEAD));
            let mut player = fighter(1, Some(item));
            arena.click(&mut player, NetworkAction::LeftClick, 2);
            assert_eq!(
                player.inventory.inner[&0].item_type,
                ItemType::Tool { wear: 2 * wear },
                "{item:?}"
            );
        }
    }

    #[test]
    fn a_cow_held_rye_eats_one_and_wants_a_mate_and_a_beef_is_not_for_it() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let mut player = fighter(1, Some(ItemId::Rye));
        player.inventory.inner.get_mut(&0).unwrap().nb = 3;
        // Held down, it eats once
        for _ in 0..5 {
            arena.tick(&mut player, &NetworkAction::RightClick, true);
        }
        assert_eq!(player.inventory.inner[&0].nb, 2);
        assert!(arena.mobs[&7].in_love > 0);
        assert!(arena.changed.contains(&7));
        // Wanting a mate already, it eats no more
        arena.click(&mut player, NetworkAction::RightClick, 2);
        assert_eq!(player.inventory.inner[&0].nb, 2);

        let mut arena = Arena::with(ServerMob::new(MobKind::Cow, AHEAD));
        let mut player = fighter(1, Some(ItemId::RawBeef));
        arena.click(&mut player, NetworkAction::RightClick, 1);
        assert_eq!(arena.mobs[&7].in_love, 0);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn a_bow_being_drawn_is_not_let_go_by_a_villager_it_sweeps_over() {
        for (drawn_ms, opens) in [(0, true), (500, false)] {
            let mut arena = Arena::with(ServerMob::new(MobKind::Farmer, AHEAD));
            let mut player = fighter(1, Some(ItemId::Bow));
            player.bow_draw_ms = drawn_ms;
            arena.tick(&mut player, &NetworkAction::RightClick, true);
            assert_eq!(arena.trades.open.contains_key(&1), opens, "{drawn_ms}");
        }
    }

    #[test]
    fn a_right_click_on_a_mob_of_a_kind_of_the_mods_goes_to_them_once_per_press() {
        let mut arena = Arena::with(ServerMob::new(MobKind::Smith, AHEAD));
        arena.scripted = vec![MobKind::Smith];
        let mut player = fighter(1, None);
        // Held down, it is one click, and the villager opens no trade
        for _ in 0..5 {
            arena.tick(&mut player, &NetworkAction::RightClick, true);
        }
        assert_eq!(arena.scripted_uses, [(1, 7)]);
        assert!(arena.trades.open.is_empty());
        arena.tick(&mut player, &NetworkAction::RightClick, false);
        arena.click(&mut player, NetworkAction::RightClick, 2);
        assert_eq!(arena.scripted_uses.len(), 3);
        // Another kind trades as before
        let mut arena = Arena::with(ServerMob::new(MobKind::Mason, AHEAD));
        arena.scripted = vec![MobKind::Smith];
        arena.tick(&mut player, &NetworkAction::RightClick, true);
        assert!(arena.scripted_uses.is_empty());
        assert!(arena.trades.open.contains_key(&1));
    }

    #[test]
    fn a_training_dummy_tells_each_blow_never_falls_and_spars_on_a_right_click_sneaking() {
        let mut arena = Arena::with(ServerMob::new(MobKind::TrainingDummy, AHEAD));
        let mut player = fighter(1, ItemId::from_name("iron_sword"));
        for _ in 0..30 {
            arena.click(&mut player, NetworkAction::LeftClick, 1);
        }
        let dummy = &arena.mobs[&7];
        assert_eq!(dummy.damage, 0, "healed at once");
        assert!(arena.slain.is_empty());
        assert_eq!(dummy.velocity, Vec3::ZERO, "thrown nowhere");
        // more blows of an iron sword than its 100 points of health take, each told
        assert!(arena.reports.len() > 20, "{}", arena.reports.len());
        assert!(arena
            .reports
            .iter()
            .all(|(id, text)| *id == 1 && text.key.starts_with("dummy.blow")));
        // A plain right click is the guard; sneaking, it sets the dummy to spar, and back
        arena.reports.clear();
        arena.click(&mut player, NetworkAction::RightClick, 1);
        assert!(!super::super::dummy::spars(&arena.mobs[&7]));
        player.is_sneaking = true;
        arena.click(&mut player, NetworkAction::RightClick, 1);
        assert!(super::super::dummy::spars(&arena.mobs[&7]));
        arena.click(&mut player, NetworkAction::RightClick, 1);
        assert!(!super::super::dummy::spars(&arena.mobs[&7]));
        let told: Vec<&str> = arena
            .reports
            .iter()
            .map(|(_, text)| text.key.as_str())
            .collect();
        assert_eq!(told, ["dummy.spars", "dummy.rests"]);
    }

    #[test]
    fn a_young_sheep_is_not_shorn_and_a_young_animal_leaves_nothing() {
        let young = ServerMob::young(MobKind::Sheep, AHEAD);
        let mut arena = Arena::with(young.clone());
        arena.click(&mut fighter(1, None), NetworkAction::RightClick, 1);
        assert!(!arena.mobs[&7].sheared);
        assert!(loot(&young, &mut StdRng::seed_from_u64(1)).is_empty());
    }

    #[test]
    fn each_animal_drops_its_loot() {
        let mut rng = StdRng::seed_from_u64(5);
        // What a kind dropped over many deaths: each item, the fewest and the most at once
        let mut drops = |kind| {
            let mut seen: HashMap<ItemId, (u32, u32)> = HashMap::new();
            let mut deaths = 0;
            for _ in 0..200 {
                let dropped = loot(&ServerMob::new(kind, AHEAD), &mut rng);
                deaths += 1;
                for (item, nb) in dropped {
                    assert!(nb > 0, "{kind:?} dropped no {item:?}");
                    let (low, high) = seen.entry(item).or_insert((nb, nb));
                    (*low, *high) = ((*low).min(nb), (*high).max(nb));
                }
            }
            assert_eq!(deaths, 200);
            let mut seen: Vec<_> = seen.into_iter().collect();
            seen.sort();
            seen
        };
        assert_eq!(drops(MobKind::Pig), [(ItemId::RawPork, (1, 3))]);
        assert_eq!(
            drops(MobKind::Cow),
            [(ItemId::RawBeef, (1, 3)), (ItemId::Leather, (1, 2))]
        );
        assert_eq!(
            drops(MobKind::Chicken),
            [(ItemId::RawChicken, (1, 1)), (ItemId::Feather, (1, 2))]
        );
        assert_eq!(drops(MobKind::Rabbit), [(ItemId::RawRabbit, (1, 1))]);
        assert_eq!(
            drops(MobKind::Sheep),
            [(ItemId::Wool, (1, 1)), (ItemId::RawMutton, (1, 2))]
        );
        // A horse leaves its hide, and its saddle when it wore one; a boat breaks into its item
        assert_eq!(drops(MobKind::Horse), [(ItemId::Leather, (1, 2))]);
        assert_eq!(drops(MobKind::Boat), [(ItemId::Boat, (1, 1))]);
        let saddled = ServerMob {
            saddled: true,
            ..ServerMob::new(MobKind::Horse, AHEAD)
        };
        assert!(loot(&saddled, &mut StdRng::seed_from_u64(9)).contains(&(ItemId::Saddle, 1)));
        for kind in [
            MobKind::Fox,
            MobKind::Wolf,
            MobKind::Goat,
            MobKind::Cat,
            MobKind::Drowner,
            MobKind::Ember,
        ] {
            assert_eq!(drops(kind), [], "{kind:?}");
        }
        // Its fang, one time in two, for the potions of strength
        assert_eq!(drops(MobKind::Gnawer), [(ItemId::GnawerFang, (1, 1))]);
        assert_eq!(drops(MobKind::Bramble), [(ItemId::Stick, (1, 3))]);
        assert_eq!(
            drops(MobKind::Stumpling),
            [(ItemId::Stick, (2, 4)), (ItemId::Charcoal, (1, 1))]
        );
        assert_eq!(
            drops(MobKind::Roller),
            [(ItemId::Cobblestone, (1, 2)), (ItemId::Flint, (1, 1))]
        );
        // Its feathers, and a gust feather one time in three
        let gust = ItemId::from_name("gust_feather").unwrap();
        let mut owl = vec![(ItemId::Feather, (1, 3)), (gust, (1, 1))];
        owl.sort();
        assert_eq!(drops(MobKind::GustOwl), owl);
        assert_eq!(
            drops(MobKind::Cinderling),
            [(ItemId::Coal, (1, 2)), (ItemId::Flint, (1, 1))]
        );
        let flints = (0..1000)
            .filter(|_| {
                loot(&ServerMob::new(MobKind::Roller, AHEAD), &mut rng)
                    .contains(&(ItemId::Flint, 1))
            })
            .count();
        assert!((150..250).contains(&flints), "{flints} flints in 1000");
        let cinder_flints = (0..1000)
            .filter(|_| {
                loot(&ServerMob::new(MobKind::Cinderling, AHEAD), &mut rng)
                    .contains(&(ItemId::Flint, 1))
            })
            .count();
        assert!(
            (60..140).contains(&cinder_flints),
            "{cinder_flints} flints in 1000"
        );
        let charcoals = (0..1000)
            .filter(|_| {
                loot(&ServerMob::new(MobKind::Stumpling, AHEAD), &mut rng)
                    .contains(&(ItemId::Charcoal, 1))
            })
            .count();
        assert!(
            (250..350).contains(&charcoals),
            "{charcoals} charcoals in 1000"
        );
        let sheared = ServerMob {
            sheared: true,
            ..ServerMob::new(MobKind::Sheep, AHEAD)
        };
        assert!(loot(&sheared, &mut rng)
            .iter()
            .all(|&(item, _)| item == ItemId::RawMutton));
    }

    #[test]
    fn a_hostile_of_the_furnace_is_twice_as_sturdy_and_leaves_twice_as_much() {
        let mob = ServerMob::new(MobKind::Roller, AHEAD).in_tier(Some(DepthTier::Furnace));
        assert_eq!(mob.max_health(), 2 * MobKind::Roller.health());
        assert_eq!(mob.experience(), 2 * MobKind::Roller.experience());
        let mut rng = StdRng::seed_from_u64(5);
        let mut gold = 0;
        for _ in 0..50 {
            let drops = loot(&mob, &mut rng);
            let nb = |id| -> u32 { drops.iter().filter(|d| d.0 == id).map(|d| d.1).sum() };
            assert!((2..=4).contains(&nb(ItemId::Cobblestone)));
            gold += nb(ItemId::GoldIngot);
        }
        assert!(gold > 0);
    }

    #[test]
    fn a_slam_hurts_and_throws_back_what_is_within_3_blocks_only() {
        use shared::players::game_mode::GameMode;
        let mut map = ServerWorldMap::default();
        // The slammer lands with its feet at the origin
        let feet = Vec3::ZERO;
        let player_at = |id: PlayerId, x: f32| {
            let mut player = Player::new(id, format!("P{id}"), Vec3::ZERO, Transform::default());
            player.game_mode = GameMode::Survival;
            player.position = Vec3::new(x, player.half_size().y, 0.5);
            player
        };
        for (id, x) in [(1, 0.5), (2, 2.5), (3, 6.0)] {
            map.players.insert(id, player_at(id, x));
        }
        let mob_at = |x: f32| {
            let kind = MobKind::Pig;
            ServerMob::new(kind, Vec3::new(x, kind.size().y / 2.0, 0.5))
        };
        map.mobs.insert(1, mob_at(-2.5));
        map.mobs.insert(2, mob_at(-7.0));
        let mut tamed = mob_at(1.5);
        tamed.owner = Some("P2".into());
        map.mobs.insert(3, tamed);
        let killed = slam(&mut map, 1, feet, &mut StdRng::seed_from_u64(1));
        assert!(killed.is_empty());
        // The near player and the near pig are hurt and thrown away; the slammer, the far ones
        // and the tamed animal are not
        let near = &map.players[&2];
        assert_eq!(near.health, MAX_HEALTH - SLAM_DAMAGE);
        assert!(near.velocity.x > 0.0, "{}", near.velocity);
        assert_eq!(map.players[&1].health, MAX_HEALTH);
        assert_eq!(map.players[&3].health, MAX_HEALTH);
        let pig = &map.mobs[&1];
        assert_eq!(pig.damage, SLAM_DAMAGE);
        assert!(
            pig.velocity.x < 0.0 && pig.velocity.y > 0.0,
            "{}",
            pig.velocity
        );
        assert!(map.changed_mobs.contains(&1));
        assert_eq!(map.mobs[&2].damage, 0);
        assert_eq!(map.mobs[&3].damage, 0);
        // Without pvp the players are spared, the creatures not; a mob just hit is too
        map.players.get_mut(&2).unwrap().invulnerable_ticks = 0;
        map.duels.pvp = false;
        slam(&mut map, 1, feet, &mut StdRng::seed_from_u64(1));
        assert_eq!(map.players[&2].health, MAX_HEALTH - SLAM_DAMAGE);
        assert_eq!(map.mobs[&1].damage, SLAM_DAMAGE);
        map.mobs.get_mut(&1).unwrap().hurt_ticks = 0;
        slam(&mut map, 1, feet, &mut StdRng::seed_from_u64(1));
        assert_eq!(map.mobs[&1].damage, 2 * SLAM_DAMAGE);
        // Slammed to death, it leaves its loot and is gone
        let pig = map.mobs.get_mut(&1).unwrap();
        pig.hurt_ticks = 0;
        pig.damage = pig.max_health() - 1;
        slam(&mut map, 1, feet, &mut StdRng::seed_from_u64(1));
        assert!(!map.mobs.contains_key(&1) && map.slain_mobs.contains(&1));
        // Under a spawn shield, a player takes nothing of it, not even the push
        map.duels.pvp = true;
        let shielded = map.players.get_mut(&2).unwrap();
        *shielded = player_at(2, 2.5);
        shielded.damage_immune = true;
        slam(&mut map, 1, feet, &mut StdRng::seed_from_u64(1));
        let shielded = &map.players[&2];
        assert_eq!(shielded.health, MAX_HEALTH);
        assert_eq!(shielded.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_gust_pushes_what_is_in_its_cone_away_and_hurts_nothing() {
        use shared::players::game_mode::GameMode;
        let mut map = ServerWorldMap::default();
        // The blower's eyes at 1.6 over the origin, looking east
        let eye = Vec3::new(0.0, 1.6, 0.0);
        let player_at = |id: PlayerId, x: f32| {
            let mut player = Player::new(id, format!("P{id}"), Vec3::ZERO, Transform::default());
            player.game_mode = GameMode::Survival;
            player.position = Vec3::new(x, player.half_size().y, 0.0);
            player
        };
        for (id, x) in [(1, 0.0), (2, 2.5)] {
            map.players.insert(id, player_at(id, x));
        }
        let mob_at = |x: f32, z: f32| {
            let kind = MobKind::Pig;
            ServerMob::new(kind, Vec3::new(x, kind.size().y / 2.0, z))
        };
        // In the cone, low on the ground; behind; beyond 6 blocks; off to the side
        map.mobs.insert(1, mob_at(3.0, 0.0));
        map.mobs.insert(2, mob_at(-3.0, 0.0));
        map.mobs.insert(3, mob_at(8.0, 0.0));
        map.mobs.insert(4, mob_at(3.0, 4.0));
        let stack = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 1,
        };
        let near = map.dropped_items.spawn(DroppedItem::new(
            stack,
            Vec3::new(4.0, 0.2, 0.5),
            Vec3::ZERO,
        ));
        let far = map.dropped_items.spawn(DroppedItem::new(
            stack,
            Vec3::new(9.0, 0.2, 0.0),
            Vec3::ZERO,
        ));
        map.dropped_items.take_changes();
        gust(&mut map, 1, eye, Vec3::X);
        let pig = &map.mobs[&1];
        assert!(
            pig.velocity.x > 10.0 && pig.velocity.y > 0.0 && !pig.on_ground,
            "{}",
            pig.velocity
        );
        assert_eq!(pig.damage, 0);
        assert!(map.changed_mobs.contains(&1));
        for id in [2, 3, 4] {
            assert_eq!(map.mobs[&id].velocity, Vec3::ZERO, "mob {id}");
        }
        let other = &map.players[&2];
        assert!(other.velocity.x > 10.0, "{}", other.velocity);
        assert_eq!(other.health, MAX_HEALTH);
        assert_eq!(map.players[&1].velocity, Vec3::ZERO);
        let item = map.dropped_items.get(near).unwrap();
        assert!(item.velocity.x > 10.0 && item.velocity.y > 0.0);
        assert_eq!(map.dropped_items.get(far).unwrap().velocity, Vec3::ZERO);
        assert!(map.dropped_items.take_changes().0.contains(&near));
        // A spawn shield takes the push too
        let shielded = map.players.get_mut(&2).unwrap();
        *shielded = player_at(2, 2.5);
        shielded.damage_immune = true;
        gust(&mut map, 1, eye, Vec3::X);
        assert_eq!(map.players[&2].velocity, Vec3::ZERO);
        // Without pvp the players are spared, the creatures not
        map.players.get_mut(&2).unwrap().velocity = Vec3::ZERO;
        map.mobs.get_mut(&1).unwrap().velocity = Vec3::ZERO;
        map.duels.pvp = false;
        gust(&mut map, 1, eye, Vec3::X);
        assert_eq!(map.players[&2].velocity, Vec3::ZERO);
        assert!(map.mobs[&1].velocity.x > 10.0);
    }
}
