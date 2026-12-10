//! The guardians of the structures: a hostile of its own in the main hall of each ruin, crypt
//! and sanctuary, between the guards of the dungeons (`guards`) and the Ember Mother (`boss`).
//!
//! A guardian is a kind (`MobKind::is_guardian`), a structure and a loot: `GUARDIANS` ties each
//! kind to the structure it keeps, the plan of a structure gives the cell it appears at
//! (`DungeonPlan::guardian`), and its kind's drops in `mobs.ron` hold the item that is its own.
//! A later structure gets one by a line in `GUARDIANS`; its sites are those of its kind of
//! dungeon (`sites_near`).
//!
//! It appears once a player comes near its structure, and walks and strikes as the other
//! hostiles do (`hostile::act` hands it to `act`): it finds its way to its prey (`chase_to`),
//! its blows leave their effect (`MobKind::inflicted_effect`), and its power is its own: the
//! Thornwarden snares who stands near (`snare`), the Hollow King steps out of the shadows behind
//! its prey (`blink`), the Obsidian Sentinel hurls embers and makes the ground erupt (`erupt`);
//! those of the great structures: the Dunecaller raises Dunelurkers from the sand (`raise`, by
//! this system, which sees the other mobs), the Iron Castellan parries from behind its shield
//! (`MobKind::guards`) and bashes who stands near (`bash`), the Tidecaller's undertow drags its
//! preys to it (`undertow`).
//! It keeps to its hall (`LEASH`), going back there without a prey and healing meanwhile. Its
//! bar shows to the players near while it fights, as the boss's. A blow never kills it: this
//! system ends it, drops its loot and remembers its place, saved, so that it never comes back
//! (`Guardians::defeated`). Out of reach of the players it despawns as any hostile, and comes
//! back whole; it is never saved.

use bevy::platform::collections::{HashMap, HashSet};

use bevy::math::{IVec2, IVec3, Vec3};
use bevy_ecs::system::{Res, ResMut};
use bevy_renet::RenetServer;
use rand::Rng;

use shared::messages::{BossBar, PlayerId, ServerToClientMessage};
use shared::players::{effects::EffectKind, movement::is_terrain_loaded, Player};
use shared::world::hostiles::{is_prey, line_of_sight, Hunt, Strike};
use shared::world::{BlockHitbox, ChunkMap, MobAction, MobId, MobKind, MobTarget, ServerMob};

use super::behavior::may_move_to;
use super::combat::{drop_loot, loot};
use super::hostile::{chase_to, distance, eyes, face, melee, prey, stand, ATTACK_SHOW_TICKS};
use super::path::Pathing;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::generation::dungeon::{region_of, DungeonKind};
use crate::world::generation::WorldGenerator;
use crate::world::simulation::LoadedGenerator;

/// A guardian: the kind that keeps a structure, by the structure's name (`/locate`'s).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guardian {
    pub structure: &'static str,
    pub kind: MobKind,
}

/// The guardian of each structure that has one.
pub const GUARDIANS: [Guardian; 6] = [
    Guardian {
        structure: "ruin",
        kind: MobKind::Thornwarden,
    },
    Guardian {
        structure: "crypt",
        kind: MobKind::HollowKing,
    },
    Guardian {
        structure: "sanctuary",
        kind: MobKind::ObsidianSentinel,
    },
    Guardian {
        structure: "temple",
        kind: MobKind::Dunecaller,
    },
    Guardian {
        structure: "fortress",
        kind: MobKind::IronCastellan,
    },
    Guardian {
        structure: "sunken_city",
        kind: MobKind::Tidecaller,
    },
];

/// The kind that guards the structure named `structure`, if one does.
pub fn guardian_of(structure: &str) -> Option<MobKind> {
    GUARDIANS
        .iter()
        .find(|guardian| guardian.structure == structure)
        .map(|guardian| guardian.kind)
}

pub use shared::world::meta::GuardianPlace;

/// A guardian that may appear: its place, its kind, and the corners of its structure.
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    pub place: GuardianPlace,
    pub kind: MobKind,
    pub min: IVec3,
    pub max: IVec3,
}

impl Site {
    /// How far `position` is from the cells of its structure.
    fn distance(&self, position: Vec3) -> f32 {
        let (min, max) = (self.min.as_vec3(), self.max.as_vec3() + 1.0);
        position.distance(position.clamp(min, max))
    }
}

/// A structure wakes its guardian while a player is this close to it, in blocks.
pub const WAKE_DISTANCE: f32 = 36.0;
/// How far from the place it appeared a guardian goes, in blocks: it lets go a prey farther.
pub const LEASH: f32 = 20.0;
/// How near its place a guardian without a prey stands, in blocks.
const HOME_SLACK: f32 = 1.5;
/// Without a prey, a guardian heals a point every this many ticks.
const HEAL_TICKS: u32 = 10;
/// How far from a guardian that fights its bar shows, in blocks.
const BAR_DISTANCE: f32 = 28.0;
/// How far from a guardian a player beats it with the others, in blocks.
const CREDIT_DISTANCE: f32 = 32.0;
/// The Thornwarden: how far its thorns snare, every how many ticks, and what they leave.
pub const SNARE_REACH: f32 = 6.0;
pub const SNARE_TICKS: u32 = 140;
const SNARE_SLOWNESS: (u8, u32) = (3, 3);
const SNARE_POISON: (u8, u32) = (1, 4);
/// The Hollow King: how far its prey must be before it steps behind it, every how many ticks,
/// how far behind, and the ticks before it strikes once there.
pub const BLINK_FAR: f32 = 5.0;
pub const BLINK_TICKS: u32 = 120;
const BLINK_BEHIND: f32 = 2.0;
const BLINK_GRACE: u32 = 12;
/// The Obsidian Sentinel: how far the ground erupts around it, every how many ticks, the burn
/// it leaves and how hard it throws; and how far a prey must be before it hurls an ember, and
/// every how many ticks.
pub const ERUPT_REACH: f32 = 5.0;
pub const ERUPT_TICKS: u32 = 160;
const ERUPT_BURN: (u8, u32) = (2, 4);
const ERUPT_THROW: f32 = 6.0;
pub const HURL_FAR: f32 = 7.0;
const HURL_TICKS: u32 = 50;
/// The Dunecaller: every how many ticks it raises a Dunelurker from the sand beside it, while
/// fewer than so many of them are within its reach.
pub const RAISE_TICKS: u32 = 200;
pub const RAISE_MOST: usize = 3;
const RAISE_REACH: f32 = 16.0;
/// The Iron Castellan: how far its shield bashes, every how many ticks, how hard it throws and
/// the weakness it leaves.
pub const BASH_REACH: f32 = 3.5;
pub const BASH_TICKS: u32 = 100;
const BASH_THROW: f32 = 9.0;
const BASH_WEAKNESS: (u8, u32) = (2, 6);
/// The Tidecaller: how far its undertow drags the preys it sees, every how many ticks, how hard,
/// and the slowness it leaves.
pub const UNDERTOW_REACH: f32 = 12.0;
pub const UNDERTOW_TICKS: u32 = 140;
const UNDERTOW_PULL: f32 = 7.0;
const UNDERTOW_SLOWNESS: (u8, u32) = (2, 4);

/// The guardians of a world. Only `defeated` is saved: after a load each comes back where it
/// is not beaten.
#[derive(Debug, Default)]
pub struct Guardians {
    /// The places whose guardian was beaten: it never comes back.
    pub defeated: HashSet<GuardianPlace>,
    /// The guardian alive at each place.
    live: HashMap<GuardianPlace, MobId>,
    /// The bar each player was last told of.
    told: HashMap<PlayerId, BossBar>,
}

impl Guardians {
    /// The guardians of a world loaded, those of `defeated` beaten.
    pub fn saved(defeated: Vec<GuardianPlace>) -> Self {
        Self {
            defeated: defeated.into_iter().collect(),
            ..Self::default()
        }
    }

    /// The places of the beaten guardians, in a fixed order, to save.
    pub fn to_saved(&self) -> Vec<GuardianPlace> {
        let mut places: Vec<GuardianPlace> = self.defeated.iter().cloned().collect();
        places.sort_by_key(|place| (place.structure.clone(), place.feet.to_array()));
        places
    }
}

/// The sites of the guardians within `reach` of `position`: those of the dungeons and the great
/// structures.
pub fn sites_near(generator: &WorldGenerator, position: Vec3, reach: f32) -> Vec<Site> {
    let at = position.floor().as_ivec3();
    let around = reach as i32;
    let first = region_of(at.x - around, at.z - around);
    let last = region_of(at.x + around, at.z + around);
    let mut sites = Vec::new();
    for x in first.x..=last.x {
        for z in first.y..=last.y {
            for kind in DungeonKind::ALL {
                let Some(guardian) = guardian_of(kind.name()) else {
                    continue;
                };
                let Some(plan) = generator.dungeon(kind, IVec2::new(x, z)) else {
                    continue;
                };
                let Some(feet) = plan.guardian else {
                    continue;
                };
                let site = Site {
                    place: GuardianPlace {
                        structure: kind.name().to_string(),
                        feet,
                    },
                    kind: guardian,
                    min: plan.min,
                    max: plan.max,
                };
                if site.distance(position) <= reach {
                    sites.push(site);
                }
            }
        }
    }
    sites
}

/// One tick of the guardians. Runs after the blows and the arrows, so that a save of the tick
/// that beat one keeps it.
pub fn guardians_system(
    mut world_map: ResMut<ServerWorldMap>,
    generator: Option<Res<LoadedGenerator>>,
    mut server: ResMut<RenetServer>,
) {
    let map = &mut *world_map;
    let sites: Vec<Site> =
        if let Some(generator) = generator.filter(|_| map.difficulty.has_hostiles()) {
            let mut sites: Vec<Site> = Vec::new();
            for player in map.players.values() {
                for site in sites_near(&generator.0, player.position, WAKE_DISTANCE) {
                    if !sites.iter().any(|known| known.place == site.place) {
                        sites.push(site);
                    }
                }
            }
            sites
        } else {
            Vec::new()
        };
    for (id, message) in step(map, &sites, &mut rand::thread_rng()) {
        server.send_game_message(id, message);
    }
}

/// One tick of the guardians, with `sites` those near the players. Returns what to tell them.
fn step(
    map: &mut ServerWorldMap,
    sites: &[Site],
    rng: &mut impl Rng,
) -> Vec<(PlayerId, ServerToClientMessage)> {
    let live: Vec<(GuardianPlace, MobId)> = map
        .guardians
        .live
        .iter()
        .map(|(place, id)| (place.clone(), *id))
        .collect();
    for (place, id) in live {
        match map.mobs.get(&id) {
            // Gone any other way than beaten (far from the players, a peaceful world): it comes
            // back whole
            None => {
                map.guardians.live.remove(&place);
            }
            Some(guardian) if guardian.damage >= guardian.max_health() => {
                map.guardians.live.remove(&place);
                beaten(map, id, place, rng);
            }
            Some(_) => {}
        }
    }
    let hatched_beaten: Vec<MobId> = map
        .mobs
        .iter()
        .filter(|(_, mob)| is_hatched(mob) && mob.damage >= mob.max_health())
        .map(|(id, _)| *id)
        .collect();
    for id in hatched_beaten {
        hatched_beaten_off(map, id, rng);
    }
    for site in sites {
        let guardians = &map.guardians;
        if guardians.defeated.contains(&site.place) || guardians.live.contains_key(&site.place) {
            continue;
        }
        let feet = site.place.feet;
        let centre = ServerMob::standing_at(
            site.kind,
            feet.x as f32 + 0.5,
            feet.y as f32,
            feet.z as f32 + 0.5,
        );
        if !is_terrain_loaded(centre, &map.chunks) {
            continue;
        }
        let guardian = ServerMob {
            home: Some(centre),
            ..ServerMob::new(site.kind, centre)
        };
        let id = super::add_mob(&mut map.mobs, &mut map.changed_mobs, guardian);
        map.guardians.live.insert(site.place.clone(), id);
    }
    raise(map);
    tell(map)
}

/// The Dunecaller's power: once its wait is over, while it fights and fewer than `RAISE_MOST`
/// Dunelurkers are within `RAISE_REACH` of it, one rises from the ground beside it, in the
/// first spot its box fits in.
fn raise(map: &mut ServerWorldMap) {
    let hatched = map
        .mobs
        .iter()
        .filter(|(_, mob)| is_hatched(mob))
        .map(|(id, _)| *id);
    let callers: Vec<MobId> = map
        .guardians
        .live
        .values()
        .copied()
        .chain(hatched)
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|id| {
            map.mobs.get(id).is_some_and(|mob| {
                mob.kind == MobKind::Dunecaller
                    && mob.power_wait == 0
                    && matches!(mob.target, MobTarget::Player(_))
            })
        })
        .collect();
    for id in callers {
        let caller = &map.mobs[&id];
        let near = map
            .mobs
            .values()
            .filter(|mob| {
                mob.kind == MobKind::Dunelurker
                    && mob.position.distance(caller.position) <= RAISE_REACH
            })
            .count();
        if near >= RAISE_MOST {
            continue;
        }
        // a hair above the floor, which the box would touch
        let feet = caller.position.y - caller.height / 2.0 + 0.01;
        let raised = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
            .into_iter()
            .map(|way| caller.position + way * 2.0)
            .map(|at| {
                let kind = MobKind::Dunelurker;
                ServerMob::new(kind, ServerMob::standing_at(kind, at.x, feet, at.z))
            })
            .find(|mob| may_move_to(mob, &map.chunks, mob.position));
        let caller = map.mobs.get_mut(&id).unwrap();
        caller.power_wait = RAISE_TICKS;
        (caller.action, caller.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
        let tier = caller.tier;
        if let Some(lurker) = raised {
            super::add_mob(&mut map.mobs, &mut map.changed_mobs, lurker.in_tier(tier));
        }
    }
}

/// Whether `mob` is a guardian a player hatched from a spawn egg: it keeps to where it was put,
/// and beaten it leaves its loot and its orb, no structure's.
fn is_hatched(mob: &ServerMob) -> bool {
    mob.kind.is_guardian() && mob.hatched.is_some()
}

/// The guardian `id` hatched from a spawn egg is beaten: it leaves its loot and its orb, and is
/// gone; no place is beaten, nor any player credited with it.
fn hatched_beaten_off(map: &mut ServerWorldMap, id: MobId, rng: &mut impl Rng) {
    map.changed_mobs.remove(&id);
    let Some(guardian) = map.mobs.remove(&id) else {
        return;
    };
    map.slain_mobs.insert(id);
    drop_loot(
        &mut map.dropped_items,
        loot(&guardian, rng),
        guardian.position,
    );
    map.dropped_items
        .drop_orb(guardian.experience(), guardian.position, rng);
}

/// The guardian `id` of `place` is beaten for good: it leaves its loot and its orb, and the
/// players near beat it.
fn beaten(map: &mut ServerWorldMap, id: MobId, place: GuardianPlace, rng: &mut impl Rng) {
    // The clients are told by the next broadcast, which no longer finds it
    map.changed_mobs.remove(&id);
    let Some(guardian) = map.mobs.remove(&id) else {
        return;
    };
    map.slain_mobs.insert(id);
    let drops = loot(&guardian, rng);
    drop_loot(&mut map.dropped_items, drops, guardian.position);
    map.dropped_items
        .drop_orb(guardian.experience(), guardian.position, rng);
    for player in map.players.values_mut() {
        if player.position.distance(guardian.position) <= CREDIT_DISTANCE {
            player.beat(guardian.kind);
        }
    }
    map.guardians.defeated.insert(place);
}

/// Tells each player what its bar shows, when that changed: the nearest guardian that fights
/// within `BAR_DISTANCE`.
fn tell(map: &mut ServerWorldMap) -> Vec<(PlayerId, ServerToClientMessage)> {
    let hatched = map.mobs.values().filter(|mob| is_hatched(mob));
    let fighting: Vec<&ServerMob> = map
        .guardians
        .live
        .values()
        .filter_map(|id| map.mobs.get(id))
        .chain(hatched)
        .filter(|guardian| matches!(guardian.target, MobTarget::Player(_)) || guardian.damage > 0)
        .collect();
    let told = &mut map.guardians.told;
    told.retain(|id, _| map.players.contains_key(id));
    let mut messages = Vec::new();
    for player in map.players.values() {
        let shown = fighting
            .iter()
            .map(|guardian| (guardian, guardian.position.distance(player.position)))
            .filter(|&(_, d)| d <= BAR_DISTANCE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(guardian, _)| BossBar {
                kind: guardian.kind,
                health: guardian.max_health().saturating_sub(guardian.damage),
                max_health: guardian.max_health(),
                size: None,
            });
        if told.get(&player.id).copied() != shown {
            messages.push((player.id, ServerToClientMessage::BossBar(shown)));
            match shown {
                Some(bar) => told.insert(player.id, bar),
                None => told.remove(&player.id),
            };
        }
    }
    messages
}

/// One step of the hunt of a guardian (`hostile::act`): it lets go a prey beyond its leash and
/// goes back to its place without one, healing; with one it uses its power when it may, else
/// strikes in reach as the Gnawer (`melee`). Returns the ember a Sentinel hurled.
#[allow(clippy::too_many_arguments)]
pub(super) fn act(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
    (hunt, strike): (Hunt, Strike),
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) -> Option<ServerMob> {
    mob.power_wait = mob.power_wait.saturating_sub(1);
    let home = mob.home.unwrap_or(mob.position);
    let found = prey(mob, chunks, players, &hunt).filter(|id| {
        players
            .get(id)
            .is_some_and(|player| player.position.distance(home) <= LEASH)
    });
    let Some(id) = found else {
        mob.target = MobTarget::None;
        go_home(mob, chunks, home, delta, rng, pathing);
        return None;
    };
    let kind = mob.kind;
    match kind {
        MobKind::Thornwarden if snare(mob, chunks, players) => None,
        MobKind::HollowKing if blink(mob, chunks, &players[&id], home) => None,
        MobKind::IronCastellan if bash(mob, players) => None,
        MobKind::Tidecaller if undertow(mob, chunks, players) => None,
        MobKind::ObsidianSentinel => {
            if erupt(mob, players) {
                return None;
            }
            let thrown = hurl(mob, chunks, &players[&id], strike.reach);
            if thrown.is_none() {
                melee(
                    mob,
                    chunks,
                    players,
                    Some(id),
                    (hunt, strike),
                    delta,
                    rng,
                    pathing,
                );
            }
            thrown
        }
        _ => {
            melee(
                mob,
                chunks,
                players,
                Some(id),
                (hunt, strike),
                delta,
                rng,
                pathing,
            );
            None
        }
    }
}

/// A guardian without a prey walks back to its place, and stands there; it heals meanwhile.
fn go_home(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    home: Vec3,
    delta: f32,
    rng: &mut impl Rng,
    pathing: &mut Pathing,
) {
    if mob.damage > 0 && rng.gen_ratio(1, HEAL_TICKS) {
        mob.damage -= 1;
    }
    if (mob.position - home).with_y(0.0).length() > HOME_SLACK {
        mob.action = MobAction::Walk;
        let speed = mob.kind.walk_speed().max(1.0);
        chase_to(mob, chunks, (home, mob.height), speed, delta, pathing);
    } else {
        mob.route = None;
        if mob.action != MobAction::Idle {
            (mob.action, mob.action_ticks) = (MobAction::Idle, 0);
        }
        stand(mob);
    }
}

/// The preys within `reach` of `mob`.
fn preys_within(mob: &ServerMob, players: &HashMap<PlayerId, Player>, reach: f32) -> Vec<PlayerId> {
    let mut near: Vec<PlayerId> = players
        .values()
        .filter(|player| is_prey(player) && distance(mob, player) <= reach)
        .map(|player| player.id)
        .collect();
    near.sort_unstable();
    near
}

/// The Thornwarden's power: once its wait is over, its thorns burst from the ground around it,
/// and every prey within `SNARE_REACH` it sees is slowed hard and poisoned. Returns whether it
/// snared, which is all it does this step.
fn snare(mob: &mut ServerMob, chunks: &ChunkMap, players: &mut HashMap<PlayerId, Player>) -> bool {
    if mob.power_wait > 0 {
        return false;
    }
    let caught: Vec<PlayerId> = preys_within(mob, players, SNARE_REACH)
        .into_iter()
        .filter(|id| line_of_sight(chunks, eyes(mob), players[id].eye_position()))
        .collect();
    if caught.is_empty() {
        return false;
    }
    for id in caught {
        let player = players.get_mut(&id).unwrap();
        player.give_effect(EffectKind::Slowness, SNARE_SLOWNESS.0, SNARE_SLOWNESS.1);
        player.give_effect(EffectKind::Poison, SNARE_POISON.0, SNARE_POISON.1);
    }
    mob.power_wait = SNARE_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
    stand(mob);
    true
}

/// The Hollow King's power: once its wait is over, a prey farther than `BLINK_FAR`, or that its
/// way does not reach, finds it standing `BLINK_BEHIND` behind it, or beside it when there is no
/// room behind, within its leash. It strikes after `BLINK_GRACE` ticks. Returns whether it
/// stepped.
fn blink(mob: &mut ServerMob, chunks: &ChunkMap, player: &Player, home: Vec3) -> bool {
    if mob.power_wait > 0 {
        return false;
    }
    let unreached = mob.route.as_ref().is_some_and(|route| !route.reaches);
    if distance(mob, player) <= BLINK_FAR && !unreached {
        return false;
    }
    let Some(spot) = blink_spot(mob, chunks, player, home) else {
        return false;
    };
    mob.position = spot;
    mob.velocity = Vec3::ZERO;
    mob.route = None;
    // The clients put it there at once, as through a portal
    mob.passes = mob.passes.wrapping_add(1);
    face(mob, player.position);
    mob.attack_wait = mob.attack_wait.max(BLINK_GRACE);
    mob.power_wait = BLINK_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Idle, 0);
    true
}

/// Where the Hollow King steps to near `player`: behind it, then around it, the first spot its
/// box fits in, on a floor and within its leash.
pub fn blink_spot(mob: &ServerMob, chunks: &ChunkMap, player: &Player, home: Vec3) -> Option<Vec3> {
    let forward = (player.camera_transform.rotation * -Vec3::Z).with_y(0.0);
    let forward = forward.try_normalize().unwrap_or(Vec3::Z);
    let feet = player.position.y - player.height / 2.0;
    let behind = -forward;
    let ways = (0..8).map(|n| {
        let turn = bevy::math::Quat::from_rotation_y(std::f32::consts::FRAC_PI_4 * n as f32);
        turn * behind
    });
    ways.map(|way| player.position.with_y(feet + mob.height / 2.0) + way * BLINK_BEHIND)
        .find(|&spot| {
            let floor = (spot - Vec3::Y * (mob.height / 2.0 + 0.5))
                .floor()
                .as_ivec3();
            let on_floor = chunks
                .get_block(floor)
                .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None));
            on_floor
                && spot.distance(home) <= LEASH
                && may_move_to(mob, chunks, spot)
                && line_of_sight(chunks, spot, player.eye_position())
        })
}

/// The Obsidian Sentinel's power: once its wait is over and a prey is within `ERUPT_REACH`, the
/// ground erupts around it: every prey there is thrown away and up, and set burning. Returns
/// whether it erupted, which is all it does this step.
fn erupt(mob: &mut ServerMob, players: &mut HashMap<PlayerId, Player>) -> bool {
    if mob.power_wait > 0 {
        return false;
    }
    let near = preys_within(mob, players, ERUPT_REACH);
    if near.is_empty() {
        return false;
    }
    for id in near {
        let player = players.get_mut(&id).unwrap();
        let away = (player.position - mob.position)
            .with_y(0.0)
            .normalize_or(Vec3::X);
        player.knock_back(away + Vec3::Y * 0.5, ERUPT_THROW);
        player.give_effect(EffectKind::Burn, ERUPT_BURN.0, ERUPT_BURN.1);
    }
    mob.power_wait = ERUPT_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
    stand(mob);
    true
}

/// The Iron Castellan's power: once its wait is over and a prey is within `BASH_REACH`, its
/// shield bashes every prey there away and up, and weakens them. Returns whether it bashed,
/// which is all it does this step.
fn bash(mob: &mut ServerMob, players: &mut HashMap<PlayerId, Player>) -> bool {
    if mob.power_wait > 0 {
        return false;
    }
    let near = preys_within(mob, players, BASH_REACH);
    let Some(&first) = near.first() else {
        return false;
    };
    face(mob, players[&first].position);
    for id in near {
        let player = players.get_mut(&id).unwrap();
        let away = (player.position - mob.position)
            .with_y(0.0)
            .normalize_or(Vec3::X);
        player.knock_back(away + Vec3::Y * 0.4, BASH_THROW);
        player.give_effect(EffectKind::Weakness, BASH_WEAKNESS.0, BASH_WEAKNESS.1);
    }
    mob.power_wait = BASH_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
    stand(mob);
    true
}

/// The Tidecaller's power: once its wait is over, every prey within `UNDERTOW_REACH` it sees and
/// farther than its blow is dragged toward it, and slowed. Returns whether it dragged one, which
/// is all it does this step.
fn undertow(
    mob: &mut ServerMob,
    chunks: &ChunkMap,
    players: &mut HashMap<PlayerId, Player>,
) -> bool {
    if mob.power_wait > 0 {
        return false;
    }
    let reach = mob.kind.strike().map_or(2.0, |strike| strike.reach);
    let dragged: Vec<PlayerId> = preys_within(mob, players, UNDERTOW_REACH)
        .into_iter()
        .filter(|id| distance(mob, &players[id]) > reach + 1.0)
        .filter(|id| line_of_sight(chunks, eyes(mob), players[id].eye_position()))
        .collect();
    if dragged.is_empty() {
        return false;
    }
    for id in dragged {
        let player = players.get_mut(&id).unwrap();
        let toward = (mob.position - player.position)
            .with_y(0.0)
            .normalize_or(Vec3::X);
        player.knock_back(toward + Vec3::Y * 0.2, UNDERTOW_PULL);
        player.give_effect(
            EffectKind::Slowness,
            UNDERTOW_SLOWNESS.0,
            UNDERTOW_SLOWNESS.1,
        );
    }
    mob.power_wait = UNDERTOW_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
    stand(mob);
    true
}

/// The Obsidian Sentinel hurls an ember (`cinder::ember`) at a prey farther than `HURL_FAR`
/// and within `reach` times 8 that it sees, every `HURL_TICKS`. Returns the ember.
fn hurl(mob: &mut ServerMob, chunks: &ChunkMap, player: &Player, reach: f32) -> Option<ServerMob> {
    let apart = distance(mob, player);
    let hurls = mob.attack_wait == 0
        && apart > HURL_FAR
        && apart <= reach * 8.0
        && line_of_sight(chunks, eyes(mob), player.eye_position());
    if !hurls {
        return None;
    }
    face(mob, player.position);
    mob.attack_wait = HURL_TICKS;
    (mob.action, mob.action_ticks) = (MobAction::Attack, ATTACK_SHOW_TICKS);
    stand(mob);
    let ember = super::cinder::ember(eyes(mob), player.position);
    Some(ember.in_tier(mob.tier))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Transform;
    use shared::world::{BlockData, BlockDirection, BlockId};

    /// A floor of stone 16 by 16 at y 0, its air above loaded.
    fn floor() -> ChunkMap {
        let mut chunks = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    chunks.insert_chunk(IVec3::new(x, y, z), Default::default());
                }
            }
        }
        for x in -12..12 {
            for z in -12..12 {
                let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
                chunks.set_block(IVec3::new(x, 0, z), stone);
            }
        }
        chunks
    }

    fn player_at(id: PlayerId, at: Vec3) -> Player {
        let mut player = Player::new(id, format!("p{id}"), at, Transform::default());
        player.position = at;
        player
    }

    fn guardian(kind: MobKind, at: Vec3) -> ServerMob {
        let centre = ServerMob::standing_at(kind, at.x, at.y, at.z);
        ServerMob {
            home: Some(centre),
            ..ServerMob::new(kind, centre)
        }
    }

    fn hunting(kind: MobKind) -> (Hunt, Strike) {
        (kind.hunt().unwrap(), kind.strike().unwrap())
    }

    #[test]
    fn each_structure_has_its_guardian_and_each_guardian_its_own_item() {
        let mut items = HashSet::new();
        for guardian in GUARDIANS {
            assert!(guardian.kind.is_guardian() && guardian.kind.is_hostile());
            assert!(DungeonKind::from_name(guardian.structure).is_some());
            assert_eq!(guardian_of(guardian.structure), Some(guardian.kind));
            let first = &guardian.kind.props().drops[0];
            // the first drop is its own item, always one, and no one else's
            assert!(items.insert(first.item), "{:?}", guardian.kind);
        }
        for kind in MobKind::ALL.into_iter().filter(|kind| kind.is_guardian()) {
            assert!(GUARDIANS.iter().any(|guardian| guardian.kind == kind));
        }
    }

    #[test]
    fn the_thornwarden_snares_who_stands_near_then_waits() {
        let chunks = floor();
        let mut mob = guardian(MobKind::Thornwarden, Vec3::new(0.5, 1.0, 0.5));
        let mut players = HashMap::from([
            (1, player_at(1, Vec3::new(3.5, 1.9, 0.5))),
            (2, player_at(2, Vec3::new(-10.5, 1.9, 0.5))),
        ]);
        assert!(snare(&mut mob, &chunks, &mut players));
        let snared = &players[&1].effects;
        assert_eq!(snared.level(EffectKind::Slowness), SNARE_SLOWNESS.0);
        assert_eq!(snared.level(EffectKind::Poison), SNARE_POISON.0);
        assert_eq!(players[&2].effects.level(EffectKind::Slowness), 0);
        assert_eq!(mob.power_wait, SNARE_TICKS);
        assert!(!snare(&mut mob, &chunks, &mut players), "it waits");
    }

    #[test]
    fn the_hollow_king_steps_behind_a_far_prey_within_its_leash() {
        let chunks = floor();
        let mut mob = guardian(MobKind::HollowKing, Vec3::new(0.5, 1.0, 0.5));
        let home = mob.home.unwrap();
        // the player looks toward -Z: the king appears on its +Z side
        let player = player_at(1, Vec3::new(0.5, 1.9, -8.5));
        assert!(blink(&mut mob, &chunks, &player, home));
        assert!(
            distance(&mob, &player) <= BLINK_BEHIND + 0.5,
            "{}",
            mob.position
        );
        assert!(mob.position.z > player.position.z);
        assert_eq!(mob.position.y, 1.0 + mob.height / 2.0);
        assert_eq!(
            (mob.power_wait, mob.attack_wait),
            (BLINK_TICKS, BLINK_GRACE)
        );
        assert_eq!(mob.passes, 1);
        // near, it walks
        let mut near = guardian(MobKind::HollowKing, Vec3::new(0.5, 1.0, 0.5));
        let close = player_at(1, Vec3::new(2.5, 1.9, 0.5));
        assert!(!blink(&mut near, &chunks, &close, home));
        // nor beyond its leash
        let mut far = guardian(MobKind::HollowKing, Vec3::new(0.5, 1.0, 0.5));
        let gone = player_at(1, Vec3::new(0.5, 1.9, -LEASH - 4.0));
        assert!(blink_spot(&far, &chunks, &gone, home).is_none());
        assert!(!blink(&mut far, &chunks, &gone, home));
    }

    #[test]
    fn the_sentinel_erupts_near_and_hurls_embers_far() {
        let chunks = floor();
        let mut mob = guardian(MobKind::ObsidianSentinel, Vec3::new(0.5, 1.0, 0.5));
        let mut players = HashMap::from([(1, player_at(1, Vec3::new(2.5, 1.9, 0.5)))]);
        assert!(erupt(&mut mob, &mut players));
        let player = &players[&1];
        assert_eq!(player.effects.level(EffectKind::Burn), ERUPT_BURN.0);
        assert!(player.velocity.x > 0.0, "thrown away");
        assert!(!erupt(&mut mob, &mut players), "it waits");
        let far = player_at(1, Vec3::new(10.5, 1.9, 0.5));
        let reach = MobKind::ObsidianSentinel.strike().unwrap().reach;
        let ember = hurl(&mut mob, &chunks, &far, reach).unwrap();
        assert_eq!(ember.kind, MobKind::Ember);
        assert!(hurl(&mut mob, &chunks, &far, reach).is_none(), "it waits");
    }

    #[test]
    fn the_castellan_bashes_who_stands_near_and_the_tidecaller_drags_who_is_far() {
        let chunks = floor();
        let mut castellan = guardian(MobKind::IronCastellan, Vec3::new(0.5, 1.0, 0.5));
        let mut players = HashMap::from([(1, player_at(1, Vec3::new(2.5, 1.9, 0.5)))]);
        assert!(MobKind::IronCastellan.guards());
        assert!(bash(&mut castellan, &mut players));
        let bashed = &players[&1];
        assert!(bashed.velocity.x > 0.0, "thrown away");
        assert_eq!(bashed.effects.level(EffectKind::Weakness), BASH_WEAKNESS.0);
        assert!(!bash(&mut castellan, &mut players), "it waits");
        let mut caller = guardian(MobKind::Tidecaller, Vec3::new(0.5, 1.0, 0.5));
        let mut players = HashMap::from([
            (1, player_at(1, Vec3::new(9.5, 1.9, 0.5))),
            (2, player_at(2, Vec3::new(-11.0, 1.9, -11.0))),
        ]);
        assert!(undertow(&mut caller, &chunks, &mut players));
        assert!(players[&1].velocity.x < 0.0, "dragged toward it");
        assert_eq!(
            players[&1].effects.level(EffectKind::Slowness),
            UNDERTOW_SLOWNESS.0
        );
        assert_eq!(
            players[&2].effects.level(EffectKind::Slowness),
            0,
            "too far"
        );
        assert!(!undertow(&mut caller, &chunks, &mut players), "it waits");
    }

    #[test]
    fn the_dunecaller_raises_dunelurkers_while_it_fights_three_at_most() {
        let mut map = ServerWorldMap {
            chunks: floor(),
            ..Default::default()
        };
        let mut caller = guardian(MobKind::Dunecaller, Vec3::new(0.5, 1.0, 0.5));
        caller.target = MobTarget::Player(1);
        let id = super::super::add_mob(&mut map.mobs, &mut map.changed_mobs, caller);
        let place = GuardianPlace {
            structure: "temple".into(),
            feet: IVec3::new(0, 1, 0),
        };
        map.guardians.live.insert(place, id);
        let lurkers = |map: &ServerWorldMap| {
            map.mobs
                .values()
                .filter(|mob| mob.kind == MobKind::Dunelurker)
                .count()
        };
        raise(&mut map);
        assert_eq!(lurkers(&map), 1);
        raise(&mut map);
        assert_eq!(lurkers(&map), 1, "it waits");
        for _ in 0..5 {
            map.mobs.get_mut(&id).unwrap().power_wait = 0;
            raise(&mut map);
        }
        assert_eq!(lurkers(&map), RAISE_MOST);
    }

    #[test]
    fn a_guardian_lets_go_a_prey_beyond_its_leash_and_goes_home_healing() {
        let chunks = floor();
        let kind = MobKind::Thornwarden;
        let mut mob = guardian(kind, Vec3::new(0.5, 1.0, 0.5));
        let home = mob.home.unwrap();
        mob.position.x += 6.0;
        mob.damage = 30;
        mob.target = MobTarget::Player(1);
        let mut players = HashMap::from([(1, player_at(1, Vec3::new(-LEASH - 2.0, 1.9, 0.5)))]);
        let mut rng = rand::thread_rng();
        let mut pathing = Pathing::default();
        for _ in 0..200 {
            mob.on_ground = true;
            act(
                &mut mob,
                &chunks,
                &mut players,
                hunting(kind),
                0.05,
                &mut rng,
                &mut pathing,
            );
            pathing = Pathing::default();
        }
        assert!(matches!(mob.target, MobTarget::None));
        assert!((mob.position - home).with_y(0.0).length() <= HOME_SLACK + 0.2);
        assert!(mob.damage < 30, "it heals");
    }

    #[test]
    fn a_guardian_appears_once_shows_its_bar_and_beaten_never_comes_back() {
        let mut map = ServerWorldMap {
            chunks: floor(),
            ..Default::default()
        };
        map.players
            .insert(1, player_at(1, Vec3::new(4.5, 1.9, 0.5)));
        let site = Site {
            place: GuardianPlace {
                structure: "crypt".into(),
                feet: IVec3::new(0, 1, 0),
            },
            kind: MobKind::HollowKing,
            min: IVec3::new(-5, 0, -5),
            max: IVec3::new(5, 4, 5),
        };
        let mut rng = rand::thread_rng();
        assert!(step(&mut map, std::slice::from_ref(&site), &mut rng).is_empty());
        step(&mut map, std::slice::from_ref(&site), &mut rng);
        let kings: Vec<MobId> = map
            .mobs
            .iter()
            .filter(|(_, mob)| mob.kind == MobKind::HollowKing)
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(kings.len(), 1, "once");
        let id = kings[0];
        // fighting, its bar shows
        map.mobs.get_mut(&id).unwrap().target = MobTarget::Player(1);
        let told = step(&mut map, std::slice::from_ref(&site), &mut rng);
        assert!(matches!(
            told[..],
            [(
                1,
                ServerToClientMessage::BossBar(Some(BossBar {
                    kind: MobKind::HollowKing,
                    ..
                }))
            )]
        ));
        // beaten: its loot, and gone for good
        let king = map.mobs.get_mut(&id).unwrap();
        king.damage = king.max_health();
        let told = step(&mut map, std::slice::from_ref(&site), &mut rng);
        assert!(matches!(
            told[..],
            [(1, ServerToClientMessage::BossBar(None))]
        ));
        assert!(!map.mobs.contains_key(&id));
        assert!(map.guardians.defeated.contains(&site.place));
        let mattock = shared::content::content()
            .item_named("gravedigger_mattock")
            .unwrap();
        assert!(map
            .dropped_items
            .to_saved()
            .iter()
            .any(|item| item.stack.item_id == mattock));
        assert_eq!(map.players[&1].progress.stats.creatures_beaten, 1);
        for _ in 0..3 {
            step(&mut map, std::slice::from_ref(&site), &mut rng);
        }
        assert!(map.mobs.values().all(|mob| mob.kind != MobKind::HollowKing));
        // saved and loaded, still beaten
        let loaded = Guardians::saved(map.guardians.to_saved());
        assert!(loaded.defeated.contains(&site.place));
    }

    #[test]
    fn a_guardian_hatched_from_an_egg_fights_where_it_was_put_and_beaten_is_gone_for_itself() {
        let mut map = ServerWorldMap {
            chunks: floor(),
            ..Default::default()
        };
        map.players
            .insert(1, player_at(1, Vec3::new(4.5, 1.9, 0.5)));
        let kind = MobKind::HollowKing;
        let egg = shared::players::blocks::SpawnedMob {
            kind,
            position: ServerMob::standing_at(kind, 0.5, 1.0, 0.5),
            size: None,
        };
        let king = crate::world::simulation::hatch(&map.chunks, &egg);
        assert_eq!(
            king.home,
            Some(egg.position),
            "it keeps to where it was put"
        );
        assert_eq!(king.hatched, Some(Vec3::new(0.5, 1.0, 0.5)));
        let id = super::super::add_mob(&mut map.mobs, &mut map.changed_mobs, king);
        let mut rng = rand::thread_rng();
        // fighting, its bar shows, with no structure near
        map.mobs.get_mut(&id).unwrap().target = MobTarget::Player(1);
        let told = step(&mut map, &[], &mut rng);
        assert!(matches!(
            told[..],
            [(
                1,
                ServerToClientMessage::BossBar(Some(BossBar {
                    kind: MobKind::HollowKing,
                    ..
                }))
            )]
        ));
        // beaten: its loot, gone, and no place beaten nor player credited
        let king = map.mobs.get_mut(&id).unwrap();
        king.damage = king.max_health();
        let told = step(&mut map, &[], &mut rng);
        assert!(matches!(
            told[..],
            [(1, ServerToClientMessage::BossBar(None))]
        ));
        assert!(!map.mobs.contains_key(&id));
        assert!(map.guardians.defeated.is_empty());
        let mattock = shared::content::content()
            .item_named("gravedigger_mattock")
            .unwrap();
        assert!(map
            .dropped_items
            .to_saved()
            .iter()
            .any(|item| item.stack.item_id == mattock));
        assert_eq!(map.players[&1].progress.stats.creatures_beaten, 0);
    }

    #[test]
    fn the_charm_keeps_fire_away_while_carried_and_the_blade_drinks() {
        let content = shared::content::content();
        let charm = content.item_named("ember_charm").unwrap();
        let mut player = player_at(1, Vec3::ZERO);
        crate::world::simulation::wear_charm(&mut player, charm, EffectKind::FireResistance);
        assert!(!player.resists_fire(), "not carried");
        let stack = shared::world::ItemStack {
            item_id: charm,
            item_type: charm.get_default_type(),
            nb: 1,
        };
        player.inventory.inner.insert(20, stack);
        for _ in 0..200 {
            crate::world::simulation::wear_charm(&mut player, charm, EffectKind::FireResistance);
            player.tick_effects();
            assert!(player.resists_fire());
        }
        player.inventory.inner.clear();
        for _ in 0..80 {
            crate::world::simulation::wear_charm(&mut player, charm, EffectKind::FireResistance);
            player.tick_effects();
        }
        assert!(!player.resists_fire(), "it wears off once dropped");
        let blade = content.item_named("thornblade").unwrap();
        assert!(super::super::combat::drinks_blood(blade));
        assert!(!super::super::combat::drinks_blood(
            shared::world::ItemId::DiamondSword
        ));
    }

    #[test]
    fn a_guardian_gone_another_way_comes_back_whole() {
        let mut map = ServerWorldMap {
            chunks: floor(),
            ..Default::default()
        };
        let site = Site {
            place: GuardianPlace {
                structure: "ruin".into(),
                feet: IVec3::new(0, 1, 0),
            },
            kind: MobKind::Thornwarden,
            min: IVec3::new(-5, 0, -5),
            max: IVec3::new(5, 4, 5),
        };
        let mut rng = rand::thread_rng();
        step(&mut map, std::slice::from_ref(&site), &mut rng);
        map.mobs.clear();
        step(&mut map, std::slice::from_ref(&site), &mut rng);
        let warden = map.mobs.values().next().unwrap();
        assert_eq!((warden.kind, warden.damage), (MobKind::Thornwarden, 0));
        assert!(map.guardians.defeated.is_empty());
    }
}
