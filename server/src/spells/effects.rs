//! What each spell does to the world when its time comes (`travel_ms`): the firebolt bursts in
//! flames and the meteor digs a crater floored with magma; the bulwark raises columns of stone
//! across the view; the rime freezes the water, raises spikes of ice and freezes the creatures;
//! the storm strikes, the tempest seven times; the bloom greens the ground, heals and grows
//! trees; the gust blows the creatures away; the grand shadow step throws them back where it
//! arrives.

use bevy::prelude::*;
use rand::seq::SliceRandom;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::spells::{Casting, Glyph, Impact, Spell, RIME_MS, TEMPEST_BOLTS_MS, WALL_MS};
use shared::world::{BlockData, BlockDirection, BlockId, WorldRules};

use super::bodies::{strike_area, strike_where, Blow};
use super::conjured::{freeze, raise};
use crate::world::data::ServerWorldMap;
use crate::world::explosion::{explode, Blast};

/// A moment of a spell, waiting for its time.
#[derive(Debug, Clone, Copy)]
pub enum Effect {
    Spark {
        caster: PlayerId,
        at: Vec3,
        power: f32,
    },
    Firebolt {
        caster: PlayerId,
        at: Vec3,
        power: f32,
    },
    Meteor {
        caster: PlayerId,
        at: Vec3,
        power: f32,
    },
    Rime {
        caster: PlayerId,
        at: Vec3,
        power: f32,
        grand: bool,
    },
    Lightning {
        caster: PlayerId,
        at: Vec3,
        power: f32,
        greatest: bool,
    },
    Bloom {
        caster: PlayerId,
        at: Vec3,
        power: f32,
        grand: bool,
    },
    /// A column of a bulwark rises by one block, from `base`, `layer` blocks up; the last
    /// layer is its crown.
    WallLayer {
        base: IVec3,
        layer: i32,
        crown: bool,
        ends_ms: u64,
    },
    /// A spike of the rime grows by one block.
    Spike {
        cell: IVec3,
        ends_ms: u64,
    },
    /// One cell of a wave of the rime or of the bloom.
    Frost {
        cell: IVec3,
        ends_ms: u64,
    },
    Green {
        cell: IVec3,
    },
    /// The ritual of the shadow step takes its caster home.
    Home {
        caster: PlayerId,
    },
}

/// Sets what `casting` does for its time, `ms` after now, at `to`.
pub fn schedule(map: &mut ServerWorldMap, casting: Casting, to: Vec3, ms: u32, rng: &mut impl Rng) {
    let (caster, power, grand) = (casting.caster, casting.power, casting.grand);
    let spells = &mut map.spells;
    match casting.spell {
        Spell::Spark => spells.after(
            ms,
            Effect::Spark {
                caster,
                at: to,
                power,
            },
        ),
        // the clients show it in the sky from the cast (`METEOR_SHOWS_MS`)
        Spell::Glyph(Glyph::Fire) if grand => spells.after(
            ms,
            Effect::Meteor {
                caster,
                at: to,
                power,
            },
        ),
        Spell::Glyph(Glyph::Fire) => spells.after(
            ms,
            Effect::Firebolt {
                caster,
                at: to,
                power,
            },
        ),
        Spell::Glyph(Glyph::Frost) => spells.after(
            ms,
            Effect::Rime {
                caster,
                at: to,
                power,
                grand,
            },
        ),
        Spell::Glyph(Glyph::Bloom) => spells.after(
            ms,
            Effect::Bloom {
                caster,
                at: to,
                power,
                grand,
            },
        ),
        Spell::Glyph(Glyph::Storm) if grand => {
            // six bolts around the spot, then the greatest on it
            for (i, &bolt_ms) in TEMPEST_BOLTS_MS.iter().enumerate() {
                let greatest = i == TEMPEST_BOLTS_MS.len() - 1;
                let at = if greatest {
                    to
                } else {
                    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
                    let distance = rng.gen_range(3.0..9.0);
                    ground_near(
                        map,
                        to + Vec3::new(angle.cos(), 0.0, angle.sin()) * distance,
                    )
                };
                map.spells.after(
                    bolt_ms,
                    Effect::Lightning {
                        caster,
                        at,
                        power,
                        greatest,
                    },
                );
            }
        }
        Spell::Glyph(Glyph::Storm) => spells.after(
            ms,
            Effect::Lightning {
                caster,
                at: to,
                power,
                greatest: false,
            },
        ),
        Spell::Glyph(Glyph::Wall) => raise_wall(map, casting, to, ms),
        Spell::Glyph(Glyph::Gust) => gust(map, casting, rng),
        Spell::Glyph(Glyph::Blink) => {
            if let (true, Some((_, arrived))) = (grand, casting.stepped) {
                map.spells.impact(Impact::Shadow, arrived, power, rng);
                let blow = Blow {
                    damage: 4.0 * power,
                    push: 12.0,
                    lift: 6.0,
                    falloff: 0.4,
                    ..default()
                };
                strike_area(map, caster, arrived, 5.0, blow, rng);
            }
        }
        Spell::Glyph(Glyph::Lift) => {
            if let Some(column) = casting.raised {
                let end = map.spells.now_ms + column.left_ms as u64;
                map.spells.lifts.push((column.base, column.height, end));
            }
        }
    }
}

/// Makes `effect` happen.
pub fn strike(map: &mut ServerWorldMap, rules: &WorldRules, effect: Effect, rng: &mut impl Rng) {
    match effect {
        Effect::Spark { caster, at, power } => {
            map.spells.impact(Impact::Spark, at, power, rng);
            let blow = Blow {
                damage: 3.0 * power,
                push: 3.0,
                falloff: 0.7,
                ..default()
            };
            strike_area(map, caster, at, 1.3, blow, rng);
            light_tnt(map, at);
        }
        Effect::Firebolt { caster, at, power } => {
            map.spells.impact(Impact::Firebolt, at, power, rng);
            blast(map, rules, at, 1.6 * power, rng);
            let blow = Blow {
                damage: 9.0 * power,
                push: 7.0,
                lift: 4.0,
                falloff: 0.45,
                burn: 120,
                ..default()
            };
            strike_area(map, caster, at, 3.4, blow, rng);
            kindle(map, at, 2.8, 0.45, rng);
        }
        Effect::Meteor { caster, at, power } => {
            map.spells.impact(Impact::Meteor, at, power, rng);
            blast(map, rules, at, 5.2 * power, rng);
            let blow = Blow {
                damage: 30.0 * power,
                push: 22.0,
                lift: 12.0,
                falloff: 0.15,
                burn: 200,
                ..default()
            };
            strike_area(map, caster, at, 10.0, blow, rng);
            floor_with_magma(map, at, 4.5, rng);
            kindle(map, at, 8.0, 0.3, rng);
        }
        Effect::Rime {
            caster,
            at,
            power,
            grand,
        } => rime(map, caster, at, power, grand, rng),
        Effect::Lightning {
            caster,
            at,
            power,
            greatest,
        } => {
            map.spells
                .impact(Impact::Lightning { greatest }, at, power, rng);
            map.spells.strikes.push(at.floor().as_ivec3() - IVec3::Y);
            let (damage, reach) = if greatest { (24.0, 5.0) } else { (11.0, 2.8) };
            let blow = Blow {
                damage: damage * power,
                push: if greatest { 14.0 } else { 6.0 },
                lift: 5.0,
                falloff: 0.5,
                burn: 60,
                ..default()
            };
            strike_area(map, caster, at, reach, blow, rng);
            // in water, the lightning runs through it to every body bathing near
            let in_water = |map: &ServerWorldMap, body: Vec3| {
                map.chunks
                    .get_block(body.floor().as_ivec3())
                    .is_some_and(|block| block.id == BlockId::Water)
            };
            if in_water(map, at) || in_water(map, at - Vec3::Y * 0.6) {
                let shock = Blow {
                    damage: 7.0 * power,
                    falloff: 0.6,
                    ..default()
                };
                let positions: Vec<Vec3> = map
                    .mobs
                    .values()
                    .map(|mob| mob.position)
                    .chain(map.players.values().map(|player| player.position))
                    .filter(|body| body.distance(at) < 9.0 && in_water(map, *body))
                    .collect();
                strike_where(map, caster, at, shock, rng, |body| {
                    positions
                        .iter()
                        .any(|p| p.distance(body) < 0.01)
                        .then(|| body.distance(at) / 9.0)
                });
            }
            if greatest {
                blast(map, rules, at, 2.4 * power, rng);
            }
            kindle(map, at, if greatest { 3.0 } else { 1.2 }, 0.5, rng);
        }
        Effect::Bloom {
            caster,
            at,
            power,
            grand,
        } => bloom(map, caster, at, power, grand, rng),
        Effect::WallLayer {
            base,
            layer,
            crown,
            ends_ms,
        } => {
            let cell = base + IVec3::Y * layer;
            let block = if crown {
                BlockId::RuneCrown
            } else {
                BlockId::ConjuredStone
            };
            if raise(map, cell, block, ends_ms) {
                push_out(map, cell);
                if layer == 0 {
                    map.spells.impact(
                        Impact::Rise,
                        cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5),
                        1.0,
                        rng,
                    );
                }
            }
        }
        Effect::Spike { cell, ends_ms } => {
            if raise(map, cell, BlockId::FrostSpike, ends_ms) {
                push_out(map, cell);
            }
        }
        Effect::Frost { cell, ends_ms } => {
            let Some(block) = map.chunks.get_block(cell).copied() else {
                return;
            };
            match block.id {
                BlockId::Water => {
                    freeze(map, cell, ends_ms);
                }
                BlockId::Fire => {
                    map.chunks.remove_block(cell);
                }
                BlockId::Lava if shared::world::liquid::is_source(&block) => {
                    map.chunks.set_block(
                        cell,
                        BlockData::new(BlockId::Obsidian, BlockDirection::Front),
                    );
                }
                _ => {}
            }
        }
        Effect::Green { cell } => green(map, cell, rng),
        Effect::Home { caster } => go_home(map, caster, rng),
    }
}

/// Takes `caster` home, to its bed or the spawn (`home::respawn_position`), in shadow.
fn go_home(map: &mut ServerWorldMap, caster: PlayerId, rng: &mut impl Rng) {
    let Some(player) = map.players.get(&caster) else {
        return;
    };
    if player.is_dead() {
        return;
    }
    let home = crate::world::home::respawn_position(map, player);
    let left = player.position;
    let Some(player) = map.players.get_mut(&caster) else {
        return;
    };
    crate::mob::pearl::teleport(player, home);
    map.spells.impact(Impact::Shadow, left, 1.0, rng);
    map.spells.impact(Impact::Shadow, home, 1.0, rng);
}

/// A blast of the spells: it breaks what it reaches, as a TNT's, and hurts the bodies as the
/// spell itself says; the clients show the spell's burst, not a TNT's.
fn blast(map: &mut ServerWorldMap, rules: &WorldRules, at: Vec3, power: f32, rng: &mut impl Rng) {
    let blasts = map.tnt.blasts.len();
    let blast = Blast {
        at,
        power,
        breaks: true,
        only: None,
        hurts: false,
        stops: Vec::new(),
    };
    explode(map, rules, &blast, rng);
    map.tnt.blasts.truncate(blasts);
}

/// Lights fires on the ground within `reach` of `at`, each cell by `chance`.
fn kindle(map: &mut ServerWorldMap, at: Vec3, reach: f32, chance: f64, rng: &mut impl Rng) {
    let centre = at.floor().as_ivec3();
    let r = reach.ceil() as i32;
    for dx in -r..=r {
        for dz in -r..=r {
            if ((dx * dx + dz * dz) as f32) > reach * reach || !rng.gen_bool(chance) {
                continue;
            }
            for dy in (-3..=3).rev() {
                let cell = centre + IVec3::new(dx, dy, dz);
                let here = map.chunks.get_block(cell).map(|b| b.id);
                let below = map.chunks.get_block(cell - IVec3::Y).map(|b| b.id);
                if here.is_none() && below.is_some_and(|id| solid(id)) {
                    map.chunks
                        .set_block(cell, BlockData::new(BlockId::Fire, BlockDirection::Front));
                    break;
                }
            }
        }
    }
}

/// Lays magma on the floor of the crater a meteor dug at `at`, and some lava in its heart.
fn floor_with_magma(map: &mut ServerWorldMap, at: Vec3, reach: f32, rng: &mut impl Rng) {
    let centre = at.floor().as_ivec3();
    let r = reach.ceil() as i32;
    for dx in -r..=r {
        for dz in -r..=r {
            let across = ((dx * dx + dz * dz) as f32).sqrt();
            if across > reach {
                continue;
            }
            // the first solid block down the column, under air
            for dy in (-7..=2).rev() {
                let cell = centre + IVec3::new(dx, dy, dz);
                let Some(block) = map.chunks.get_block(cell).copied() else {
                    continue;
                };
                if !solid(block.id) {
                    break;
                }
                let chance = 0.85 - across as f64 / reach as f64 * 0.6;
                if rng.gen_bool(chance.clamp(0.05, 0.9)) {
                    let id = if across < 1.2 && rng.gen_bool(0.5) {
                        BlockId::Lava
                    } else {
                        BlockId::Magma
                    };
                    map.chunks
                        .set_block(cell, BlockData::new(id, BlockDirection::Front));
                }
                break;
            }
        }
    }
}

/// Lights a TNT a spark hits.
fn light_tnt(map: &mut ServerWorldMap, at: Vec3) {
    for cell in [
        at.floor().as_ivec3(),
        (at + Vec3::Y * 0.1).floor().as_ivec3(),
    ] {
        if map
            .chunks
            .get_block(cell)
            .is_some_and(|b| b.id == BlockId::Tnt)
        {
            map.chunks.set_block(
                cell,
                BlockData {
                    level: shared::world::explosion::LIT_TNT,
                    ..BlockData::new(BlockId::Tnt, BlockDirection::Front)
                },
            );
        }
    }
}

/// The ground under or over `at`: the top of the first solid block within a few of it.
fn ground_near(map: &ServerWorldMap, at: Vec3) -> Vec3 {
    let column = at.floor().as_ivec3();
    for dy in (-8..=8).rev() {
        let cell = column + IVec3::Y * dy;
        let ground = map.chunks.get_block(cell).is_some_and(|b| solid(b.id));
        let free = map
            .chunks
            .get_block(cell + IVec3::Y)
            .is_none_or(|b| !solid(b.id));
        if ground && free {
            return Vec3::new(at.x, (cell.y + 1) as f32, at.z);
        }
    }
    at
}

/// The cell of the ground a column rises from near `at`: the first empty cell over a solid one,
/// looked for a few blocks up and down.
fn wall_base(map: &ServerWorldMap, at: IVec3) -> Option<IVec3> {
    for dy in (-6..=4).rev() {
        let cell = at + IVec3::Y * dy;
        let below = map
            .chunks
            .get_block(cell - IVec3::Y)
            .is_some_and(|b| solid(b.id));
        let here = map.chunks.get_block(cell).is_none_or(|b| !solid(b.id));
        if below && here {
            return Some(cell);
        }
    }
    None
}

/// Raises the columns of a bulwark across the view at `to`: 5 of 3 blocks and a crown, 13 of 6
/// for a grand one, rising from the middle outward, layer after layer.
fn raise_wall(map: &mut ServerWorldMap, casting: Casting, to: Vec3, ms: u32) {
    let across = Vec3::new(-casting.aim.z, 0.0, casting.aim.x).normalize_or(Vec3::X);
    let (half, height, lasts): (i32, i32, u32) = if casting.grand {
        (6, 6, WALL_MS.1)
    } else {
        (2, 3, WALL_MS.0)
    };
    let height = (height as f32 * casting.power).round() as i32;
    let ends_ms = map.spells.now_ms + ms as u64 + lasts as u64;
    let centre = to - casting.aim.normalize_or_zero() * 0.3;
    for i in -half..=half {
        let at = (centre + across * i as f32).floor().as_ivec3();
        let Some(base) = wall_base(map, at) else {
            continue;
        };
        for layer in 0..=height {
            let delay = ms + (i.unsigned_abs() * 60 + layer as u32 * 70);
            map.spells.after(
                delay,
                Effect::WallLayer {
                    base,
                    layer,
                    crown: layer == height,
                    ends_ms: ends_ms + i.unsigned_abs() as u64 * 50,
                },
            );
        }
    }
}

/// A body standing in a cell a spell raises a block in is thrown up out of it.
fn push_out(map: &mut ServerWorldMap, cell: IVec3) {
    let low = cell.as_vec3();
    let high = low + Vec3::ONE;
    for player in map.players.values_mut() {
        let half = player.half_size();
        let (min, max) = (player.position - half, player.position + half);
        if min.cmplt(high).all() && max.cmpgt(low).all() {
            player.launch(Vec3::Y * 10.0);
        }
    }
    for (id, mob) in map.mobs.iter_mut() {
        if mob.kind.is_projectile() || mob.kind.is_boss() {
            continue;
        }
        let half = Vec3::new(mob.width, mob.height, mob.depth.max(mob.width)) / 2.0;
        let (min, max) = (mob.position - half, mob.position + half);
        if min.cmplt(high).all() && max.cmpgt(low).all() {
            mob.position.y = mob.position.y.max(high.y + mob.height / 2.0);
            mob.velocity.y = 6.0;
            mob.on_ground = false;
            map.changed_mobs.insert(*id);
        }
    }
}

/// The rime at `at`: the water around freezes in a wave (its surface, a lake's for a grand
/// one), the fires go out, the lava sources harden; spikes of ice rise; the bodies are hurt
/// and frozen.
fn rime(
    map: &mut ServerWorldMap,
    caster: PlayerId,
    at: Vec3,
    power: f32,
    grand: bool,
    rng: &mut impl Rng,
) {
    let reach = if grand { 10.0 } else { 4.5 } * power;
    map.spells
        .impact(Impact::Rime { radius: reach }, at, power, rng);
    let lasts = if grand { RIME_MS.1 } else { RIME_MS.0 } as u64;
    let ends_ms = map.spells.now_ms + lasts;
    let centre = at.floor().as_ivec3();
    let r = reach.ceil() as i32;
    let depth = if grand { 2 } else { 1 };
    for dx in -r..=r {
        for dz in -r..=r {
            let across = ((dx * dx + dz * dz) as f32).sqrt();
            if across > reach {
                continue;
            }
            // a wave of 16 blocks a second
            let delay = (across / 16.0 * 1000.0) as u32;
            let mut frozen = 0;
            for dy in (-4..=3).rev() {
                let cell = centre + IVec3::new(dx, dy, dz);
                let Some(block) = map.chunks.get_block(cell) else {
                    continue;
                };
                let id = block.id;
                if id == BlockId::Water {
                    // under the surface no deeper than `depth`
                    if frozen < depth {
                        frozen += 1;
                        map.spells.after(delay, Effect::Frost { cell, ends_ms });
                    }
                } else if id == BlockId::Fire || id == BlockId::Lava {
                    map.spells.after(delay, Effect::Frost { cell, ends_ms });
                } else if solid(id) {
                    break;
                }
            }
        }
    }
    // the spikes, on the ground around
    let spikes = if grand { 22 } else { 5 };
    let tall = if grand { 2..=5 } else { 1..=3 };
    for _ in 0..spikes {
        let angle = rng.gen_range(0.0..std::f32::consts::TAU);
        let distance = reach * rng.gen_range(0.15f32..1.0).sqrt();
        let spot = at + Vec3::new(angle.cos(), 0.0, angle.sin()) * distance;
        let Some(base) = wall_base(map, spot.floor().as_ivec3()) else {
            continue;
        };
        let height = rng.gen_range(tall.clone());
        let delay = (distance / 16.0 * 1000.0) as u32;
        for layer in 0..height {
            map.spells.after(
                delay + layer * 60,
                Effect::Spike {
                    cell: base + IVec3::Y * layer as i32,
                    ends_ms: ends_ms + rng.gen_range(0..4000),
                },
            );
        }
    }
    let blow = Blow {
        damage: if grand { 8.0 } else { 5.0 } * power,
        falloff: 0.5,
        freeze: if grand { 160 } else { 90 },
        douses: true,
        ..default()
    };
    strike_area(map, caster, at, reach + 0.5, blow, rng);
}

/// The bloom at `at`: a wave greens the ground, flowers it, thaws and puts out the fires,
/// grows the saplings; the players in it are healed. A grand bloom grows a tree where it was
/// cast, and others around.
fn bloom(
    map: &mut ServerWorldMap,
    caster: PlayerId,
    at: Vec3,
    power: f32,
    grand: bool,
    rng: &mut impl Rng,
) {
    let reach = if grand { 12.0 } else { 5.0 } * power;
    map.spells
        .impact(Impact::Bloom { radius: reach }, at, power, rng);
    let centre = at.floor().as_ivec3();
    let r = reach.ceil() as i32;
    for dx in -r..=r {
        for dz in -r..=r {
            let across = ((dx * dx + dz * dz) as f32).sqrt();
            if across > reach {
                continue;
            }
            let delay = (across / 11.0 * 1000.0) as u32;
            for dy in -4..=4 {
                let cell = centre + IVec3::new(dx, dy, dz);
                if map.chunks.get_block(cell).is_some() {
                    map.spells.after(delay, Effect::Green { cell });
                }
            }
        }
    }
    let heal = Blow {
        heal: if grand { 10 } else { 4 },
        ..default()
    };
    strike_area(map, caster, at, reach, heal, rng);
    if grand {
        let mut spots = vec![at];
        for _ in 0..3 {
            let angle = rng.gen_range(0.0..std::f32::consts::TAU);
            spots.push(at + Vec3::new(angle.cos(), 0.0, angle.sin()) * rng.gen_range(5.0..9.0));
        }
        for spot in spots {
            let ground = ground_near(map, spot).floor().as_ivec3();
            let soil = map.chunks.get_block(ground - IVec3::Y).map(|b| b.id);
            if !matches!(soil, Some(BlockId::Grass | BlockId::Dirt)) {
                continue;
            }
            if map
                .chunks
                .get_block(ground)
                .is_some_and(|b| !b.id.is_replaceable())
            {
                continue;
            }
            let sapling = [
                "oak_sapling",
                "apple_sapling",
                "willow_sapling",
                "spruce_sapling",
            ]
            .choose(rng)
            .and_then(|name| BlockId::from_name(name));
            if let Some(sapling) = sapling {
                map.chunks
                    .set_block(ground, BlockData::new(sapling, BlockDirection::Front));
                crate::world::ticks::grow_tree(&mut map.chunks, ground, sapling, rng.gen());
            }
        }
    }
}

/// One cell of a bloom's wave.
fn green(map: &mut ServerWorldMap, cell: IVec3, rng: &mut impl Rng) {
    let Some(block) = map.chunks.get_block(cell).copied() else {
        return;
    };
    let above = map.chunks.get_block(cell + IVec3::Y).map(|b| b.id);
    match block.id {
        BlockId::Dirt if above.is_none() => {
            map.chunks
                .set_block(cell, BlockData::new(BlockId::Grass, BlockDirection::Front));
        }
        BlockId::Grass if above.is_none() && rng.gen_bool(0.3) => {
            let flower = ["poppy", "dandelion", "tall_grass", "tall_grass", "fern"]
                .choose(rng)
                .and_then(|name| BlockId::from_name(name));
            if let Some(flower) = flower {
                map.chunks.set_block(
                    cell + IVec3::Y,
                    BlockData::new(flower, BlockDirection::Front),
                );
            }
        }
        BlockId::Fire => {
            map.chunks.remove_block(cell);
        }
        BlockId::Snow | BlockId::Ice => {
            map.chunks.set_block(cell, water());
        }
        BlockId::RimeIce | BlockId::FrostSpike => {
            super::conjured::release(map, cell);
        }
        id if shared::world::growth::is_sapling(id) && rng.gen_bool(0.6) => {
            crate::world::ticks::grow_tree(&mut map.chunks, cell, id, rng.gen());
        }
        _ => {}
    }
}

/// Whether `id` is a block a body stands on and a spell stops at.
fn solid(id: BlockId) -> bool {
    !matches!(id.get_hitbox(), shared::world::BlockHitbox::None)
        && shared::world::liquid::Liquid::of(id).is_none()
}

fn water() -> BlockData {
    BlockData::new(BlockId::Water, BlockDirection::Front)
}

/// The gust of `casting`: the bodies in a cone along its aim are blown away, the fires in it go
/// out; a grand one tears the leaves and the plants off.
fn gust(map: &mut ServerWorldMap, casting: Casting, rng: &mut impl Rng) {
    let (reach, push, damage) = if casting.grand {
        (18.0, 26.0, 4.0)
    } else {
        (10.0, 15.0, 1.0)
    };
    let reach = reach * casting.power;
    let toward = casting.aim.normalize_or(Vec3::X);
    let from = casting.from;
    map.spells
        .impact(Impact::Gust { toward, reach }, from, casting.power, rng);
    let blow = Blow {
        damage: damage * casting.power,
        push: push * casting.power,
        lift: 5.0,
        falloff: 0.35,
        douses: true,
        ..default()
    };
    // thrown along the gust, not away from its caster's eyes alone
    let caster = casting.caster;
    let within = |body: Vec3| {
        let offset = body - from;
        let along = offset.dot(toward);
        (along > 0.0 && along < reach && offset.normalize_or_zero().dot(toward) > 0.55)
            .then(|| along / reach)
    };
    strike_where(map, caster, from - toward * 2.0, blow, rng, within);
    // the fires, and for a grand gust the leaves and the plants, along it
    let steps = (reach * 2.0) as i32;
    for step in 1..steps {
        let along = step as f32 * 0.5;
        let width = (along * 0.6).ceil() as i32;
        let centre = from + toward * along;
        for dx in -width..=width {
            for dy in -width..=width {
                for dz in -width..=width {
                    let cell = (centre + Vec3::new(dx as f32, dy as f32, dz as f32))
                        .floor()
                        .as_ivec3();
                    let Some(block) = map.chunks.get_block(cell) else {
                        continue;
                    };
                    let id = block.id;
                    let torn = casting.grand
                        && (id.is_replaceable()
                            || id.name().is_some_and(|n| n.ends_with("leaves")))
                        && shared::world::liquid::Liquid::of(id).is_none();
                    if id == BlockId::Fire || torn {
                        map.chunks.remove_block(cell);
                    }
                }
            }
        }
    }
}
