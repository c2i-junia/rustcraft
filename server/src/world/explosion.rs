//! The TNT and the blasts, on the server (`shared::world::explosion` holds the shared rules).
//!
//! A TNT block is lit by a flint and steel (`explosion::LIT_TNT`, set by the shared simulation),
//! by fire or lava beside it, by the signal, or by another blast: it then becomes a primed TNT
//! (`PrimedTnt`), which falls, blinks on the clients and blows up when its fuse runs out. A
//! blast (`explode`), a TNT's or a mod's (`world.explode`), breaks the blocks around by their
//! resistance, but those of the shields (`Tnts::shields`) and all of them while
//! `WorldRules::blast_breaking` is off, drops some of them, lights the TNT it reaches with a
//! short fuse, and hurts and throws the players, the mobs and the primed TNT by their distance
//! and how much of them it sees. The clients are told of each blast (`ServerToClientMessage::
//! Blast`) and of the primed TNT (`PrimedTnts`); the blocks broken reach them as any block.
//!
//! The primed TNT are not saved: a world closed while one burns loses it.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::{
    messages::{PlayerId, PrimedTntView, ServerToClientMessage, BLAST_HEARD},
    players::{blocks::BrokenBlock, game_mode::DamageSource},
    world::{
        explosion::{
            blast_cells, blast_damage, blast_push, exposure, impact, is_tnt, CHAIN_FUSE_TICKS,
            LIT_TNT, TNT_FUSE_TICKS, TNT_POWER,
        },
        global_block_to_chunk_pos,
        signal::power_at,
        BlockHitbox, BlockId, ChunkMap, WorldRules, SIX_OFFSETS,
    },
    TICKS_PER_SECOND,
};

use super::data::ServerWorldMap;
use crate::network::extensions::SendGameMessageExtension;

/// The width of a primed TNT, a little less than a block, as Minecraft's.
const PRIMED_SIZE: f32 = 0.98;
/// How fast a primed TNT falls faster, in blocks per second per second, and the most it falls.
const GRAVITY: f32 = 16.0;
const FASTEST_FALL: f32 = 40.0;
/// What a primed TNT keeps of its horizontal speed at each tick on the ground.
const GROUND_FRICTION: f32 = 0.7;
/// The hop a primed TNT lit where it stood makes, in blocks per second, as Minecraft's.
const LIT_HOP: f32 = 4.0;

/// A TNT lit, on its way to blowing up.
#[derive(Debug, Clone, PartialEq)]
pub struct PrimedTnt {
    /// The centre of its bottom face.
    pub at: Vec3,
    pub velocity: Vec3,
    /// The ticks left before it blows up.
    pub fuse: u32,
    pub on_ground: bool,
    /// Whether it blows up when its fuse runs out: a mod's may only vanish then, for the mod to
    /// blow it up itself (`world.prime-tnt`).
    pub detonates: bool,
}

impl PrimedTnt {
    /// The centre of its box.
    pub fn centre(&self) -> Vec3 {
        self.at + Vec3::Y * PRIMED_SIZE / 2.0
    }
}

/// What a blast does (`explode`).
#[derive(Debug, Clone, PartialEq)]
pub struct Blast {
    /// Its centre.
    pub at: Vec3,
    /// Its power: a TNT's is `TNT_POWER`.
    pub power: f32,
    /// Whether it breaks blocks at all, as far as the rule and the shields let it.
    pub breaks: bool,
    /// The only cells it may break, if given: a mini-game lets it break what the players
    /// placed, never its map.
    pub only: Option<HashSet<IVec3>>,
    /// Whether it hurts the players: a mod that keeps its own count of their health hurts them
    /// itself from the hits (`BlastOutcome::hits`). The mobs are hurt in any case.
    pub hurts: bool,
    /// The blocks that stop it as bedrock does, whatever their resistance: a mini-game's
    /// blast-proof glass.
    pub stops: Vec<BlockId>,
}

impl Blast {
    /// The blast of a TNT at `at`.
    pub fn tnt(at: Vec3) -> Self {
        Self {
            at,
            power: TNT_POWER,
            breaks: true,
            only: None,
            hurts: true,
            stops: Vec::new(),
        }
    }
}

/// What a blast did: the cells it broke, and each player it hit, with the points of health the
/// hit is worth (taken from it if the blast `hurts`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlastOutcome {
    pub broken: Vec<IVec3>,
    pub hits: Vec<(PlayerId, u32)>,
}

/// The primed TNT of the world, the blasts of the tick, and the boxes no blast breaks a block in.
#[derive(Debug, Default)]
pub struct Tnts {
    pub primed: HashMap<u32, PrimedTnt>,
    next_id: u32,
    /// The blasts since the last broadcast, centre and power, which the clients are told of.
    pub blasts: Vec<(Vec3, f32)>,
    /// Whether a primed TNT was lit, moved or blew up since the last broadcast.
    changed: bool,
    /// Whether the clients were last sent some primed TNT, which an empty list takes away.
    sent_any: bool,
    /// The boxes no blast breaks a block in, `(min, max)` with both corners in: the shields a
    /// mod raised (`world.set-blast-shields`). Not saved.
    pub shields: Vec<(IVec3, IVec3)>,
}

impl Tnts {
    /// Primes a TNT whose block was at `cell`, to blow up in `fuse` ticks. Its block is the
    /// caller's to remove.
    pub fn prime(&mut self, cell: IVec3, fuse: u32, rng: &mut impl Rng) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        // as Minecraft's, it hops up and a little aside
        let angle = rng.gen_range(0.0..std::f32::consts::TAU);
        let velocity = Vec3::new(angle.cos() * 0.4, LIT_HOP, angle.sin() * 0.4);
        self.primed.insert(
            id,
            PrimedTnt {
                at: cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5),
                velocity,
                fuse,
                on_ground: false,
                detonates: true,
            },
        );
        self.changed = true;
        id
    }

    /// Whether a box of the shields holds `cell`.
    pub fn shielded(&self, cell: IVec3) -> bool {
        self.shields
            .iter()
            .any(|(min, max)| cell.cmpge(*min).all() && cell.cmple(*max).all())
    }

    /// The primed TNT as the clients draw them.
    fn views(&self) -> Vec<PrimedTntView> {
        let mut views: Vec<PrimedTntView> = self
            .primed
            .iter()
            .map(|(&id, tnt)| PrimedTntView {
                id,
                at: tnt.at,
                fuse: tnt.fuse,
            })
            .collect();
        views.sort_by_key(|view| view.id);
        views
    }
}

/// Blows `blast` up in the world: breaks the blocks it reaches (`explosion::blast_cells`) where
/// `rules` and the shields let it, drops one in `power` of them (all that a chest or a furnace
/// held), lights the TNT it reaches with a short fuse, hurts and throws the players, the mobs
/// and the primed TNT around, and tells the clients. The portals whose wall it broke close.
pub fn explode(
    map: &mut ServerWorldMap,
    rules: &WorldRules,
    blast: &Blast,
    rng: &mut impl Rng,
) -> BlastOutcome {
    let mut outcome = BlastOutcome::default();
    if !blast.at.is_finite() || blast.power.is_nan() || blast.power <= 0.0 {
        return outcome;
    }
    let power = blast.power.min(MOST_POWER);
    let centre = blast.at;
    map.tnt.blasts.push((centre, power));

    // The blocks, then the TNT among them
    let breaking = blast.breaks && rules.blast_breaking;
    let tnt = &map.tnt;
    let only = blast.only.as_ref();
    let stops = &blast.stops;
    let cells = blast_cells(
        &map.chunks,
        centre,
        power,
        rng,
        |cell, block| {
            let allowed = !tnt.shielded(cell) && only.is_none_or(|only| only.contains(&cell));
            // the TNT is lit even when nothing else breaks, but where a shield stands
            allowed && (breaking || is_tnt(block))
        },
        |block| stops.contains(&block.id),
    );
    for cell in cells {
        let Some(block) = map.chunks.get_block(cell).copied() else {
            continue;
        };
        if is_tnt(&block) {
            map.chunks.remove_block(cell);
            let fuse = rng.gen_range(CHAIN_FUSE_TICKS);
            map.tnt.prime(cell, fuse, rng);
            outcome.broken.push(cell);
            continue;
        }
        let contents = map.chunks.take_container(cell);
        let furnace = map.chunks.take_furnace(cell);
        map.chunks.remove_block(cell);
        outcome.broken.push(cell);
        let broken = BrokenBlock {
            position: cell,
            block: block.id,
            contents,
            furnace,
            harvested: rng.gen_range(0.0..1.0) < 1.0 / power,
        };
        map.dropped_items.drop_block_items(&broken, rng);
    }

    // The bodies around
    let reach = power * 2.0;
    for player in map.players.values_mut() {
        // a spawn shield takes the whole blast, its push too (`Player::damage_immune`)
        if player.is_dead() || !player.game_mode.takes_damage() || player.damage_immune {
            continue;
        }
        let distance = player.position.distance(centre);
        if distance >= reach {
            continue;
        }
        let half = player.half_size();
        let seen = exposure(
            &map.chunks,
            centre,
            player.position - half,
            player.position + half,
        );
        let hit = impact(distance, power, seen);
        let damage = blast_damage(hit, power);
        if damage == 0 {
            continue;
        }
        outcome.hits.push((player.id, damage));
        if blast.hurts {
            player.hurt(damage, DamageSource::Blast);
        }
        player.launch(blast_push(centre, player.position, hit));
    }
    let near: Vec<_> = map
        .mobs
        .iter()
        .filter(|(_, mob)| {
            !mob.kind.is_projectile() && !mob.kind.is_villager() && !mob.kind.is_vehicle()
        })
        .filter(|(_, mob)| mob.position.distance(centre) < reach)
        .map(|(id, _)| *id)
        .collect();
    for id in near {
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        let half = Vec3::new(mob.width, mob.height, mob.depth) / 2.0;
        let seen = exposure(
            &map.chunks,
            centre,
            mob.position - half,
            mob.position + half,
        );
        let hit = impact(mob.position.distance(centre), power, seen);
        let damage = blast_damage(hit, power);
        if damage == 0 {
            continue;
        }
        map.changed_mobs.insert(id);
        // Nothing hurts an orb of ether: the blast throws it, as it struck it last
        if mob.kind.is_orb() {
            if mob.hex.frozen == 0 {
                mob.velocity += blast_push(centre, mob.position, hit);
                mob.on_ground = false;
            }
            continue;
        }
        mob.damage += damage;
        mob.hurt_ticks = crate::mob::combat::MOB_INVULNERABILITY_TICKS;
        // a giant goes where its own system moves it, and falls dead by it (`mob::giants`)
        if !mob.kind.is_boss() && !mob.kind.is_giant() {
            mob.velocity = blast_push(centre, mob.position, hit);
            mob.on_ground = false;
        }
        if mob.damage >= mob.max_health() && !mob.kind.is_unique() && !mob.kind.is_giant() {
            let (drops, position) = (crate::mob::combat::loot(mob, rng), mob.position);
            let points = mob.experience();
            crate::mob::combat::drop_loot(&mut map.dropped_items, drops, position);
            map.dropped_items.drop_orb(points, position, rng);
            map.mobs.remove(&id);
            map.changed_mobs.remove(&id);
            map.slain_mobs.insert(id);
        }
    }
    for tnt in map.tnt.primed.values_mut() {
        let middle = tnt.at + Vec3::Y * PRIMED_SIZE / 2.0;
        let hit = impact(middle.distance(centre), power, 1.0);
        if hit > 0.0 {
            tnt.velocity += blast_push(centre, middle, hit);
            tnt.on_ground = false;
        }
    }
    super::portals::remove_unfit_portals(&mut map.chunks);
    outcome
}

/// The most power a blast has: a mod's beyond it is cut to it, so that one call never breaks a
/// mountain.
pub const MOST_POWER: f32 = 10.0;

/// The TNT blocks lit since the last broadcast, from the cells changed meanwhile: a TNT lit by a
/// flint and steel (`LIT_TNT`), or by the signal, or with fire or lava beside it, wherever the
/// TNT, the fire or the lava came from.
pub fn lit_tnt(chunks: &ChunkMap) -> Vec<IVec3> {
    let mut looked = HashSet::new();
    let mut lit = Vec::new();
    for changed in chunks.changed_blocks() {
        for cell in std::iter::once(changed).chain(SIX_OFFSETS.iter().map(|o| changed + *o)) {
            if !looked.insert(cell) {
                continue;
            }
            let Some(block) = chunks.get_block(cell) else {
                continue;
            };
            if block.id != BlockId::Tnt {
                continue;
            }
            let burning = SIX_OFFSETS.iter().any(|offset| {
                chunks
                    .get_block(cell + *offset)
                    .is_some_and(|side| matches!(side.id, BlockId::Fire | BlockId::Lava))
            });
            if block.level == LIT_TNT || burning || power_at(chunks, cell) > 0 {
                lit.push(cell);
            }
        }
    }
    lit.sort_by_key(|cell| (cell.x, cell.y, cell.z));
    lit
}

/// Whether the box of a primed TNT whose bottom is centred on `at` overlaps a block it stands on
/// or bumps into.
fn collides(chunks: &ChunkMap, at: Vec3) -> bool {
    let half = PRIMED_SIZE / 2.0;
    let min = (at - Vec3::new(half, 0.0, half)).floor().as_ivec3();
    let max = (at + Vec3::new(half, PRIMED_SIZE, half) - Vec3::splat(1e-4))
        .floor()
        .as_ivec3();
    for x in min.x..=max.x {
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                let cell = IVec3::new(x, y, z);
                if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&cell)) {
                    return true;
                }
                let solid = chunks
                    .get_block(cell)
                    .is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None));
                if solid {
                    return true;
                }
            }
        }
    }
    false
}

/// One tick of a primed TNT: it falls, slides and burns down. Returns whether it blows up now.
fn step(chunks: &ChunkMap, tnt: &mut PrimedTnt, delta: f32) -> bool {
    tnt.velocity.y = (tnt.velocity.y - GRAVITY * delta).max(-FASTEST_FALL);
    for axis in [Vec3::Y, Vec3::X, Vec3::Z] {
        let move_by = tnt.velocity * axis * delta;
        if move_by == Vec3::ZERO {
            continue;
        }
        let next = tnt.at + move_by;
        if collides(chunks, next) {
            if axis == Vec3::Y && tnt.velocity.y < 0.0 {
                tnt.on_ground = true;
            }
            tnt.velocity -= tnt.velocity * axis;
        } else {
            tnt.at = next;
            if axis == Vec3::Y {
                tnt.on_ground = false;
            }
        }
    }
    if tnt.on_ground {
        tnt.velocity.x *= GROUND_FRICTION;
        tnt.velocity.z *= GROUND_FRICTION;
    }
    tnt.fuse = tnt.fuse.saturating_sub(1);
    tnt.fuse == 0
}

/// Primes the TNT lit in the tick, moves the primed TNT, and blows up those whose fuse ran out.
/// Runs after every other change of the blocks of the tick, before the portals are looked at.
pub fn tnt_system(mut world_map: ResMut<ServerWorldMap>, rules: Res<WorldRules>) {
    let map = &mut *world_map;
    let mut rng = rand::thread_rng();
    tick(map, &rules, &mut rng);
}

/// `tnt_system` on `map`.
pub fn tick(map: &mut ServerWorldMap, rules: &WorldRules, rng: &mut impl Rng) {
    for cell in lit_tnt(&map.chunks) {
        map.chunks.remove_block(cell);
        map.tnt.prime(cell, TNT_FUSE_TICKS, rng);
    }
    if map.tnt.primed.is_empty() {
        return;
    }
    let delta = 1.0 / TICKS_PER_SECOND as f32;
    let mut due = Vec::new();
    for (&id, tnt) in map.tnt.primed.iter_mut() {
        if step(&map.chunks, tnt, delta) {
            due.push(id);
        }
    }
    map.tnt.changed = true;
    due.sort_unstable();
    for id in due {
        if let Some(tnt) = map.tnt.primed.remove(&id) {
            if tnt.detonates {
                explode(map, rules, &Blast::tnt(tnt.centre()), rng);
            }
        }
    }
}

/// Tells each player of the blasts of the tick within `BLAST_HEARD` blocks, and of the primed
/// TNT within as far when they changed.
pub fn broadcast_tnt_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
) {
    let map = &mut *world_map;
    let blasts = std::mem::take(&mut map.tnt.blasts);
    let changed = std::mem::take(&mut map.tnt.changed);
    let send_primed = changed || (map.tnt.sent_any && map.tnt.primed.is_empty());
    if blasts.is_empty() && !send_primed {
        return;
    }
    let views = map.tnt.views();
    map.tnt.sent_any = !views.is_empty();
    for player in map.players.values() {
        for &(at, power) in &blasts {
            if player.position.distance(at) <= BLAST_HEARD {
                server.send_game_message(player.id, ServerToClientMessage::Blast { at, power });
            }
        }
        if send_primed {
            let near = views
                .iter()
                .filter(|view| view.at.distance(player.position) <= BLAST_HEARD)
                .copied()
                .collect();
            server.send_game_message(player.id, ServerToClientMessage::PrimedTnts(near));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::players::game_mode::{DeathCause, GameMode};
    use shared::players::Player;
    use shared::world::{BlockData, BlockDirection, MobKind, ServerMob};

    /// A world of air over a stone floor whose top is at y = 0, x and z from -32 to 63.
    fn floor() -> ServerWorldMap {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::splat(63));
        chunks.fill_box(
            IVec3::new(-32, -16, -32),
            IVec3::new(63, 0, 63),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        ServerWorldMap {
            chunks,
            ..Default::default()
        }
    }

    fn place(map: &mut ServerWorldMap, cell: IVec3, id: BlockId) {
        map.chunks
            .set_block(cell, BlockData::new(id, BlockDirection::Front));
    }

    fn player_at(map: &mut ServerWorldMap, id: PlayerId, feet: Vec3) {
        let mut player = Player::new(id, format!("P{id}"), Vec3::ZERO, Transform::default());
        player.game_mode = GameMode::Survival;
        player.position = feet + Vec3::Y * player.half_size().y;
        map.players.insert(id, player);
    }

    fn run(map: &mut ServerWorldMap, ticks: u32) {
        let rules = WorldRules::default();
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..ticks {
            tick(map, &rules, &mut rng);
            map.chunks.take_changed_blocks();
        }
    }

    const TNT: IVec3 = IVec3::new(8, 1, 8);

    #[test]
    fn a_tnt_lit_by_a_flint_and_steel_blows_up_four_seconds_later() {
        let mut map = floor();
        map.chunks.take_changed_blocks();
        map.chunks.set_block(
            TNT,
            BlockData {
                level: LIT_TNT,
                ..BlockData::new(BlockId::Tnt, BlockDirection::Front)
            },
        );
        run(&mut map, 1);
        assert_eq!(map.chunks.get_block(TNT), None, "the block is primed");
        assert_eq!(map.tnt.primed.len(), 1);
        run(&mut map, TNT_FUSE_TICKS - 2);
        assert_eq!(map.tnt.primed.len(), 1, "it still burns");
        // it hopped and fell back where it was lit
        let primed = map.tnt.primed.values().next().unwrap().clone();
        assert!(primed.on_ground);
        assert!((primed.at.y - 1.0).abs() < 0.01, "{primed:?}");
        run(&mut map, 1);
        assert!(map.tnt.primed.is_empty(), "it blew up");
        assert_eq!(map.tnt.blasts.len(), 1);
        // a hole in the floor under it
        assert_eq!(map.chunks.get_block(IVec3::new(8, 0, 8)), None);
        assert!(map.chunks.get_block(IVec3::new(8, -10, 8)).is_some());
    }

    #[test]
    fn a_plain_tnt_waits_and_fire_lava_or_the_signal_beside_it_lights_it() {
        for beside in [
            None,
            Some(BlockId::Fire),
            Some(BlockId::Lava),
            Some(BlockId::Lever),
        ] {
            let mut map = floor();
            place(&mut map, TNT, BlockId::Tnt);
            run(&mut map, 1);
            if let Some(beside) = beside {
                let mut block = BlockData::new(beside, BlockDirection::Front);
                if beside == BlockId::Lever {
                    block.level = shared::world::signal::state::ON;
                }
                map.chunks.set_block(TNT + IVec3::X, block);
                run(&mut map, 1);
            }
            assert_eq!(
                map.tnt.primed.len(),
                usize::from(beside.is_some()),
                "{beside:?}"
            );
        }
        // a TNT placed by a fire is lit as well
        let mut map = floor();
        place(&mut map, TNT + IVec3::X, BlockId::Fire);
        run(&mut map, 1);
        place(&mut map, TNT, BlockId::Tnt);
        run(&mut map, 1);
        assert_eq!(map.tnt.primed.len(), 1);
    }

    #[test]
    fn a_blast_lights_the_tnt_around_with_a_short_fuse_in_a_chain() {
        let mut map = floor();
        // 4 blocks apart: a blast lights the next, never the one after
        for x in [8, 12, 16] {
            place(&mut map, IVec3::new(x, 1, 8), BlockId::Tnt);
        }
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast::tnt(Vec3::new(5.5, 1.5, 8.5)),
            &mut StdRng::seed_from_u64(1),
        );
        assert!(outcome.broken.contains(&IVec3::new(8, 1, 8)));
        assert_eq!(map.tnt.primed.len(), 1, "the nearest only");
        let fuse = map.tnt.primed.values().next().unwrap().fuse;
        assert!(CHAIN_FUSE_TICKS.contains(&fuse), "{fuse}");
        map.chunks.take_changed_blocks();
        // its own blast lights the next, and that one the last
        run(&mut map, 30);
        run(&mut map, 30);
        assert_eq!(map.chunks.get_block(IVec3::new(16, 1, 8)), None);
        assert!(map.tnt.primed.is_empty());
        assert!(map.tnt.blasts.len() >= 3);
    }

    #[test]
    fn a_blast_hurts_by_distance_throws_away_and_spares_who_hides_behind_a_wall() {
        let mut map = floor();
        player_at(&mut map, 1, Vec3::new(10.5, 1.0, 8.5));
        player_at(&mut map, 2, Vec3::new(13.5, 1.0, 8.5));
        player_at(&mut map, 3, Vec3::new(8.5, 1.0, 13.5));
        // a wall between the blast and the third
        map.chunks.fill_box(
            IVec3::new(0, 1, 11),
            IVec3::new(16, 6, 11),
            BlockId::Obsidian,
        );
        let at = Vec3::new(8.5, 1.5, 8.5);
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast::tnt(at),
            &mut StdRng::seed_from_u64(1),
        );
        let hit = |id| outcome.hits.iter().find(|(p, _)| *p == id).map(|(_, d)| *d);
        let (near, far) = (hit(1).unwrap(), hit(2).unwrap());
        assert!(near > far, "{near} {far}");
        assert_eq!(hit(3), None, "behind the wall");
        assert_eq!(map.players[&3].health, 20);
        // the near one died of it, the far one is hurt and thrown away from the blast
        assert!(map.players[&1].is_dead());
        assert_eq!(map.players[&1].death_cause, Some(DeathCause::BlownUp));
        let far_one = &map.players[&2];
        assert!(
            far_one.health < 20 && !far_one.is_dead(),
            "{}",
            far_one.health
        );
        assert!(far_one.velocity.x > 0.0, "{:?}", far_one.velocity);
    }

    /// A spawn shield (`Player::damage_immune`) takes the whole blast: no damage, no push.
    #[test]
    fn a_blast_does_nothing_to_a_player_under_a_spawn_shield() {
        let mut map = floor();
        player_at(&mut map, 1, Vec3::new(10.5, 1.0, 8.5));
        map.players.get_mut(&1).unwrap().damage_immune = true;
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast::tnt(Vec3::new(8.5, 1.5, 8.5)),
            &mut StdRng::seed_from_u64(1),
        );
        assert!(outcome.hits.is_empty());
        assert_eq!(map.players[&1].health, 20);
        assert_eq!(map.players[&1].velocity, Vec3::ZERO);
    }

    #[test]
    fn a_blast_that_hurts_no_player_still_hits_and_throws_them_and_hurts_the_mobs() {
        let mut map = floor();
        player_at(&mut map, 1, Vec3::new(11.5, 1.0, 8.5));
        map.mobs
            .insert(1, ServerMob::new(MobKind::Pig, Vec3::new(6.5, 1.5, 8.5)));
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast {
                hurts: false,
                ..Blast::tnt(Vec3::new(8.5, 1.5, 8.5))
            },
            &mut StdRng::seed_from_u64(1),
        );
        assert_eq!(outcome.hits.len(), 1);
        assert_eq!(map.players[&1].health, 20);
        assert!(map.players[&1].velocity.x > 0.0);
        // the pig was blown up
        assert!(map.mobs.is_empty());
        assert!(map.slain_mobs.contains(&1));
    }

    #[test]
    fn the_rule_and_the_shields_keep_the_blocks_but_not_the_bodies() {
        let at = Vec3::new(8.5, 1.5, 8.5);
        let mut map = floor();
        player_at(&mut map, 1, Vec3::new(10.5, 1.0, 8.5));
        let rules = WorldRules {
            blast_breaking: false,
            ..Default::default()
        };
        let outcome = explode(
            &mut map,
            &rules,
            &Blast::tnt(at),
            &mut StdRng::seed_from_u64(1),
        );
        assert!(outcome.broken.is_empty());
        assert!(map.players[&1].health < 20);

        let mut map = floor();
        map.tnt
            .shields
            .push((IVec3::splat(-32), IVec3::new(63, 0, 63)));
        place(&mut map, IVec3::new(8, 2, 8), BlockId::Dirt);
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast::tnt(at),
            &mut StdRng::seed_from_u64(1),
        );
        assert_eq!(
            outcome.broken,
            vec![IVec3::new(8, 2, 8)],
            "above the shield"
        );

        // a mod's list of what it may break
        let mut map = floor();
        let only = IVec3::new(8, 0, 8);
        let outcome = explode(
            &mut map,
            &WorldRules::default(),
            &Blast {
                only: Some(HashSet::from([only])),
                ..Blast::tnt(at)
            },
            &mut StdRng::seed_from_u64(1),
        );
        assert_eq!(outcome.broken, vec![only]);
    }

    #[test]
    fn a_blast_drops_a_share_of_what_it_breaks_and_what_a_chest_held() {
        let mut map = floor();
        let mut dirt = 0;
        for seed in 0..10 {
            let mut world = floor();
            world
                .chunks
                .fill_box(IVec3::new(4, 1, 4), IVec3::new(12, 5, 12), BlockId::Dirt);
            let outcome = explode(
                &mut world,
                &WorldRules::default(),
                &Blast::tnt(Vec3::new(8.5, 3.5, 8.5)),
                &mut StdRng::seed_from_u64(seed),
            );
            dirt += outcome.broken.len();
            map.dropped_items = world.dropped_items;
        }
        assert!(dirt > 100);
        // some of the last blast's cells dropped
        let (dropped, _) = map.dropped_items.take_changes();
        assert!(!dropped.is_empty());
    }

    #[test]
    fn a_portal_whose_wall_a_blast_breaks_closes() {
        use shared::world::{FaceDirection, Portal, PortalColor};
        let mut map = floor();
        // a wall of dirt facing +Z, x in 0..=3, y in 10..=12, z = 0, a portal on it
        map.chunks
            .fill_box(IVec3::new(0, 10, 0), IVec3::new(3, 12, 0), BlockId::Dirt);
        let portal = Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 10, 0),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        };
        map.chunks.portals_mut().insert(portal);
        assert!(portal.fits(&map.chunks));
        map.chunks.take_changed_blocks();
        explode(
            &mut map,
            &WorldRules::default(),
            &Blast::tnt(Vec3::new(1.5, 11.0, 2.0)),
            &mut StdRng::seed_from_u64(1),
        );
        assert!(map.chunks.portals().is_empty());
    }
}
