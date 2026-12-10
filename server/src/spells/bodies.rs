//! What the spells do to the bodies they reach: the players (but their caster, and those the
//! rules of combat keep from it, `Duels::may_hurt`) and the mobs (but the projectiles, the
//! villagers and the vehicles). A mob a spell kills drops its loot, as one an arrow kills does.
//! A mob may be held in a hex (`Hex`): frozen, it neither moves nor strikes; burning, it is
//! hurt every second.

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::effects::EffectKind;
use shared::players::game_mode::DamageSource;
use shared::world::{hostiles::is_prey, MobId, ServerMob};

use crate::mob::combat::{drop_loot, loot, wound};
use crate::world::data::ServerWorldMap;

/// What a spell does to each body it reaches.
#[derive(Debug, Clone, Copy, Default)]
pub struct Blow {
    /// The points of health it takes at the centre; less toward the edge, by `falloff`.
    pub damage: f32,
    /// How hard it throws the body away from the centre, in blocks/s, and up.
    pub push: f32,
    pub lift: f32,
    /// The share of the damage and push left at the edge of the reach.
    pub falloff: f32,
    /// Ticks the mob burns, and freezes; the player burns (`burning_ticks`), and is slowed.
    pub burn: u16,
    pub freeze: u16,
    /// Health given back to the players, rather than taken (the bloom), and its regeneration.
    pub heal: u32,
    /// Whether it puts out what burns.
    pub douses: bool,
}

/// Whether a mob is a body the spells reach.
fn is_body(mob: &ServerMob) -> bool {
    !mob.kind.is_projectile() && !mob.kind.is_villager() && !mob.kind.is_vehicle()
}

/// The point where the first body in the way from `from` to `to` is met, but the caster's.
pub fn first_in_the_way(
    map: &ServerWorldMap,
    caster: PlayerId,
    from: Vec3,
    to: Vec3,
) -> Option<Vec3> {
    let length = from.distance(to);
    if length <= f32::EPSILON {
        return None;
    }
    let direction = (to - from) / length;
    // the bodies near the way only, each a box about its middle
    let near = |centre: Vec3, half: Vec3| {
        let along = (centre - from).dot(direction).clamp(0.0, length);
        (from + direction * along).distance(centre) <= half.length() + 0.5
    };
    let boxes: Vec<(Vec3, Vec3)> = map
        .mobs
        .values()
        .filter(|mob| is_body(mob))
        .map(|mob| {
            let half = Vec3::new(mob.width, mob.height, mob.depth.max(mob.width)) / 2.0 + 0.25;
            (mob.position, half)
        })
        .chain(
            map.players
                .values()
                .filter(|player| player.id != caster && is_prey(player))
                .map(|player| (player.position, player.half_size() + 0.25)),
        )
        .filter(|(centre, half)| near(*centre, *half))
        .collect();
    if boxes.is_empty() {
        return None;
    }
    let mut t = 0.5;
    while t < length {
        let point = from + direction * t;
        if boxes
            .iter()
            .any(|(centre, half)| (point - *centre).abs().cmple(*half).all())
        {
            return Some(point);
        }
        t += 0.25;
    }
    None
}

/// `blow` on every body within `reach` of `centre`, cast by `caster`. Returns how many it
/// reached.
pub fn strike_area(
    map: &mut ServerWorldMap,
    caster: PlayerId,
    centre: Vec3,
    reach: f32,
    blow: Blow,
    rng: &mut impl Rng,
) -> usize {
    strike_where(map, caster, centre, blow, rng, |body| {
        let distance = body.distance(centre);
        (distance < reach).then(|| distance / reach)
    })
}

/// `blow` on every body for which `share` gives how far toward the edge of the blow it stands,
/// from 0 at the centre to 1 at the edge, thrown away from `centre`.
pub fn strike_where(
    map: &mut ServerWorldMap,
    caster: PlayerId,
    centre: Vec3,
    blow: Blow,
    rng: &mut impl Rng,
    share: impl Fn(Vec3) -> Option<f32>,
) -> usize {
    let mut reached = 0;
    let scale = |edge: f32| 1.0 - (1.0 - blow.falloff) * edge.clamp(0.0, 1.0);
    let away = |body: Vec3| {
        let horizontal = Vec3::new(body.x - centre.x, 0.0, body.z - centre.z);
        horizontal.normalize_or(Vec3::X)
    };
    let duels = &map.duels;
    for player in map.players.values_mut() {
        if player.id == caster && blow.heal == 0 {
            continue;
        }
        let Some(edge) = share(player.position) else {
            continue;
        };
        if player.is_dead() {
            continue;
        }
        reached += 1;
        let k = scale(edge);
        if blow.heal > 0 {
            player.health = (player.health + blow.heal).min(shared::players::game_mode::MAX_HEALTH);
            player.give_effect(EffectKind::Regeneration, 1, 6);
            player.burning_ticks = 0;
            continue;
        }
        // a spawn shield takes nothing of a blow, its push and its spell too
        // (`Player::damage_immune`)
        if !duels.may_hurt(caster, player.id) || player.damage_immune {
            continue;
        }
        if blow.douses {
            player.burning_ticks = 0;
        }
        let damage = (blow.damage * k).round() as u32;
        if damage > 0 {
            player.hurt(damage, DamageSource::Spell(caster));
        }
        if blow.push > 0.0 || blow.lift > 0.0 {
            player.launch(away(player.position) * blow.push * k + Vec3::Y * blow.lift * k);
        }
        if blow.burn > 0 {
            player.burning_ticks = player.burning_ticks.max(blow.burn);
        }
        if blow.freeze > 0 {
            player.give_effect(EffectKind::Slowness, 3, (blow.freeze / 20).max(1) as u32);
        }
    }
    if blow.heal > 0 {
        return reached;
    }
    let near: Vec<(MobId, f32)> = map
        .mobs
        .iter()
        .filter(|(_, mob)| is_body(mob))
        .filter_map(|(id, mob)| share(mob.position).map(|edge| (*id, edge)))
        .collect();
    for (id, edge) in near {
        reached += 1;
        let k = scale(edge);
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        let push = away(mob.position) * blow.push * k;
        let damage = (blow.damage * k).round() as u32;
        if blow.douses {
            mob.hex.burning = 0;
        }
        if blow.burn > 0 {
            mob.hex.burning = mob.hex.burning.max(blow.burn);
            mob.hex.frozen = 0;
        }
        if blow.freeze > 0 && !mob.kind.is_boss() {
            mob.hex.freeze(blow.freeze);
        }
        map.changed_mobs.insert(id);
        hurt_mob(
            map,
            id,
            caster,
            damage,
            push + Vec3::Y * (blow.lift * k),
            rng,
        );
    }
    reached
}

/// Hurts the mob `id` by `damage`, thrown at `push`, for `caster`: a mob it kills drops its
/// loot and is gone.
pub fn hurt_mob(
    map: &mut ServerWorldMap,
    id: MobId,
    caster: PlayerId,
    damage: u32,
    push: Vec3,
    rng: &mut impl Rng,
) {
    let Some(mob) = map.mobs.get_mut(&id) else {
        return;
    };
    // Nothing hurts an orb of ether: a spell throws it (`mob::orb`)
    if mob.kind.is_orb() {
        crate::mob::orb::struck(mob, caster, push);
        map.changed_mobs.insert(id);
        return;
    }
    if damage == 0 {
        if push != Vec3::ZERO && !mob.kind.is_boss() && !mob.pinned && mob.hex.frozen == 0 {
            mob.velocity = push;
            mob.on_ground = false;
        }
        return;
    }
    // a spell is no blow: it hurts a mob just hurt all the same
    let frozen = mob.hex.frozen > 0;
    let dies = wound(mob, caster, damage, if frozen { Vec3::ZERO } else { push });
    if frozen {
        mob.velocity = Vec3::ZERO;
    } else if push.y > 0.0 && !mob.kind.is_boss() && !mob.pinned {
        mob.velocity.y = mob.velocity.y.max(push.y);
    }
    map.changed_mobs.insert(id);
    if dies {
        kill(map, id, caster, rng);
    }
}

/// The mob `id` dies of a spell of `caster`: it drops its loot and its experience.
fn kill(map: &mut ServerWorldMap, id: MobId, caster: PlayerId, rng: &mut impl Rng) {
    let Some(mob) = map.mobs.remove(&id) else {
        return;
    };
    if let Some(player) = map.players.get_mut(&caster) {
        player.beat(mob.kind);
    }
    drop_loot(&mut map.dropped_items, loot(&mob, rng), mob.position);
    map.dropped_items
        .drop_orb(mob.experience(), mob.position, rng);
    map.changed_mobs.remove(&id);
    map.slain_mobs.insert(id);
}

/// Counts the hexes of the mobs down: a frozen mob thaws, a burning one is hurt each second, and
/// put out in water or rain.
pub fn tick_hexes(map: &mut ServerWorldMap, rng: &mut impl Rng) {
    let mut burnt = Vec::new();
    for (id, mob) in map.mobs.iter_mut() {
        let hex = &mut mob.hex;
        if hex.frozen == 0 && hex.burning == 0 {
            continue;
        }
        if hex.frozen > 0 {
            hex.frozen -= 1;
            mob.velocity.x = 0.0;
            mob.velocity.z = 0.0;
            if hex.frozen == 0 {
                map.changed_mobs.insert(*id);
            }
        }
        if hex.burning > 0 {
            let wet = map
                .chunks
                .get_block(mob.position.floor().as_ivec3())
                .is_some_and(|block| block.id == shared::world::BlockId::Water);
            hex.burning = if wet { 0 } else { hex.burning - 1 };
            if hex.burning % 20 == 19 {
                burnt.push(*id);
            }
            if hex.burning == 0 {
                map.changed_mobs.insert(*id);
            }
        }
    }
    for id in burnt {
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        mob.damage += 1;
        map.changed_mobs.insert(id);
        // a giant falls dead by its own system (`mob::giants`)
        if mob.damage >= mob.max_health() && !mob.kind.is_unique() && !mob.kind.is_giant() {
            let striker = match mob.target {
                shared::world::MobTarget::Player(player) => player,
                _ => 0,
            };
            kill(map, id, striker, rng);
        }
    }
}
