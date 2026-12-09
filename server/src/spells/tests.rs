use super::*;
use shared::players::game_mode::{DeathCause, GameMode};
use shared::players::spells::{Casting, RIME_MS, WALL_MS};
use shared::players::Player;
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap, MobKind, ServerMob};

/// A world of air over a stone floor whose top is at y = 0, x and z from -32 to 63.
fn floor() -> ServerWorldMap {
    let mut chunks = ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::splat(63));
    chunks.fill_box(
        IVec3::new(-32, -16, -32),
        IVec3::new(63, -1, 63),
        BlockId::Stone,
    );
    chunks.fill_box(
        IVec3::new(-32, 0, -32),
        IVec3::new(63, 0, 63),
        BlockId::Dirt,
    );
    chunks.take_changed_blocks();
    ServerWorldMap {
        chunks,
        ..Default::default()
    }
}

fn player_at(map: &mut ServerWorldMap, id: PlayerId, feet: Vec3) {
    let mut player = Player::new(id, format!("P{id}"), Vec3::ZERO, Transform::default());
    player.game_mode = GameMode::Survival;
    player.position = feet + Vec3::Y * player.half_size().y;
    map.players.insert(id, player);
}

fn mob_at(map: &mut ServerWorldMap, kind: MobKind, feet: Vec3) -> shared::world::MobId {
    let mut mob = ServerMob::new(kind, feet);
    mob.position = feet + Vec3::Y * mob.height / 2.0;
    let id = map.mobs.keys().max().map_or(1, |id| id + 1);
    map.mobs.insert(id, mob);
    id
}

/// `spell` cast by the player 1, from 1.6 above the floor at the origin toward `target`.
fn cast(map: &mut ServerWorldMap, spell: Spell, grand: bool, target: Vec3) {
    let from = Vec3::new(0.5, 2.6, 0.5);
    map.spells.cast.push(Casting {
        caster: 1,
        spell,
        grand,
        power: 1.0,
        from,
        aim: (target - from).normalize(),
        target,
        block: Some((target - Vec3::Y * 0.1).floor().as_ivec3()),
        raised: None,
        stepped: None,
        ritual: None,
    });
}

/// Runs the spells for `ms`, tick by tick.
fn run(map: &mut ServerWorldMap, ms: u64) {
    let rules = WorldRules::default();
    for _ in 0..ms / TICK_MS {
        tick(map, &rules);
    }
}

fn block(map: &ServerWorldMap, cell: IVec3) -> Option<BlockId> {
    map.chunks.get_block(cell).map(|b| b.id)
}

#[test]
fn a_firebolt_bursts_where_it_was_traced_hurting_burning_and_digging() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let target = Vec3::new(12.5, 1.0, 0.5);
    let gnawer = mob_at(&mut map, MobKind::Gnawer, Vec3::new(13.0, 1.0, 1.5));
    cast(&mut map, Spell::Glyph(Glyph::Fire), false, target);
    run(&mut map, 100);
    assert_eq!(map.spells.seen.len(), 1, "the clients are told of the cast");
    assert!(map.mobs[&gnawer].damage == 0, "not there yet");
    run(&mut map, 500);
    let hurt = map
        .mobs
        .get(&gnawer)
        .is_none_or(|mob| mob.damage > 0 && mob.hex.burning > 0);
    assert!(hurt, "the Gnawer is hurt and burning, or dead");
    assert!(
        map.spells
            .impacts
            .iter()
            .any(|i| i.impact == Impact::Firebolt),
        "the clients are shown the burst"
    );
    // the blast dug into the dirt at its foot
    assert_ne!(block(&map, IVec3::new(12, 0, 0)), Some(BlockId::Dirt));
    // the caster, far, is untouched
    assert_eq!(
        map.players[&1].health,
        shared::players::game_mode::MAX_HEALTH
    );
}

#[test]
fn a_firebolt_stops_at_the_first_creature_in_its_way() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    mob_at(&mut map, MobKind::Gnawer, Vec3::new(6.5, 1.8, 0.5));
    cast(
        &mut map,
        Spell::Glyph(Glyph::Fire),
        false,
        Vec3::new(20.5, 1.0, 0.5),
    );
    run(&mut map, 50);
    let to = map.spells.seen[0].to;
    assert!(to.x < 7.5 && to.x > 5.0, "{to:?}");
}

#[test]
fn a_meteor_strikes_three_seconds_later_and_leaves_a_crater_floored_with_magma() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let target = Vec3::new(20.5, 1.0, 20.5);
    cast(&mut map, Spell::Glyph(Glyph::Fire), true, target);
    run(&mut map, 3000);
    assert!(block(&map, IVec3::new(20, 0, 20)).is_some(), "not yet");
    run(&mut map, 600);
    let mut hot = 0;
    for dx in -5..=5 {
        for dz in -5..=5 {
            for y in -8..=0 {
                if matches!(
                    block(&map, IVec3::new(20 + dx, y, 20 + dz)),
                    Some(BlockId::Magma | BlockId::Lava)
                ) {
                    hot += 1;
                }
            }
        }
    }
    assert!(hot > 10, "{hot} blocks of magma");
    assert!(map.players[&1].health > 0);
}

#[test]
fn a_bulwark_rises_across_the_view_then_crumbles_to_what_was_there() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    // the view along +x: the wall stands along z
    cast(
        &mut map,
        Spell::Glyph(Glyph::Wall),
        false,
        Vec3::new(8.5, 1.0, 0.5),
    );
    run(&mut map, 1500);
    for z in -2..=2 {
        for y in 1..=3 {
            assert_eq!(
                block(&map, IVec3::new(8, y, z)),
                Some(BlockId::ConjuredStone),
                "{z} {y}"
            );
        }
        assert_eq!(block(&map, IVec3::new(8, 4, z)), Some(BlockId::RuneCrown));
    }
    // a save keeps none of it
    let chunk = map.chunks.chunk(IVec3::ZERO).unwrap().clone();
    let saved = without_conjured(chunk, IVec3::ZERO, &map);
    assert_eq!(saved.get(IVec3::new(8, 1, 0)).map(|b| b.id), None);
    run(&mut map, WALL_MS.0 as u64 + 500);
    for z in -2..=2 {
        for y in 1..=4 {
            assert_eq!(block(&map, IVec3::new(8, y, z)), None);
        }
    }
    assert!(map
        .spells
        .impacts
        .iter()
        .any(|i| i.impact == Impact::Crumble));
}

#[test]
fn a_column_rising_under_a_creature_throws_it_up() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let gnawer = mob_at(&mut map, MobKind::Gnawer, Vec3::new(8.5, 1.0, 0.5));
    cast(
        &mut map,
        Spell::Glyph(Glyph::Wall),
        false,
        Vec3::new(8.5, 1.0, 0.5),
    );
    run(&mut map, 300);
    assert!(map.mobs[&gnawer].velocity.y > 0.0 || map.mobs[&gnawer].position.y > 2.0);
}

#[test]
fn the_rime_freezes_a_pond_into_ice_that_holds_then_thaws_back_into_water() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    map.chunks
        .fill_box(IVec3::new(6, -2, -4), IVec3::new(14, 0, 4), BlockId::Water);
    let drowner = mob_at(&mut map, MobKind::Gnawer, Vec3::new(10.5, 1.0, 4.0));
    cast(
        &mut map,
        Spell::Glyph(Glyph::Frost),
        false,
        Vec3::new(10.5, 0.95, 0.5),
    );
    run(&mut map, 1000);
    assert_eq!(block(&map, IVec3::new(10, 0, 0)), Some(BlockId::RimeIce));
    assert_eq!(
        block(&map, IVec3::new(10, -1, 0)),
        Some(BlockId::Water),
        "only its surface"
    );
    assert!(
        map.mobs[&drowner].hex.frozen > 0,
        "a creature on the shore is frozen"
    );
    // a save keeps the water under the ice
    let chunk = map.chunks.chunk(IVec3::ZERO).unwrap().clone();
    let saved = without_conjured(chunk, IVec3::ZERO, &map);
    assert_eq!(
        saved.get(IVec3::new(10, 0, 0)).map(|b| b.id),
        Some(BlockId::Water)
    );
    run(&mut map, RIME_MS.0 as u64 + 5000);
    assert_eq!(block(&map, IVec3::new(10, 0, 0)), Some(BlockId::Water));
    assert_eq!(map.mobs[&drowner].hex.frozen, 0, "and thawed");
}

#[test]
fn a_frozen_creature_neither_moves_nor_strikes() {
    let mut map = floor();
    let gnawer = mob_at(&mut map, MobKind::Gnawer, Vec3::new(4.5, 1.0, 0.5));
    map.mobs.get_mut(&gnawer).unwrap().hex.freeze(40);
    map.mobs.get_mut(&gnawer).unwrap().velocity = Vec3::new(5.0, 0.0, 0.0);
    run(&mut map, 50);
    assert_eq!(map.mobs[&gnawer].velocity.x, 0.0);
}

#[test]
fn lightning_strikes_where_it_was_traced_and_runs_through_the_water() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    player_at(&mut map, 2, Vec3::new(10.5, 1.0, 0.5));
    map.spells_rules_pvp();
    cast(
        &mut map,
        Spell::Glyph(Glyph::Storm),
        false,
        Vec3::new(10.5, 1.0, 0.5),
    );
    run(&mut map, 900);
    assert!(map.players[&2].health < shared::players::game_mode::MAX_HEALTH);
    assert_eq!(map.spells.strikes.len(), 1, "the clients see the bolt");
    // killed, it is the caster's spell that got it
    map.players.get_mut(&2).unwrap().health = 1;
    map.players.get_mut(&2).unwrap().invulnerable_ticks = 0;
    cast(
        &mut map,
        Spell::Glyph(Glyph::Storm),
        false,
        Vec3::new(10.5, 1.0, 0.5),
    );
    run(&mut map, 900);
    assert_eq!(map.players[&2].death_cause, Some(DeathCause::Spellbound(1)));
}

#[test]
fn a_tempest_strikes_seven_times() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    cast(
        &mut map,
        Spell::Glyph(Glyph::Storm),
        true,
        Vec3::new(20.5, 1.0, 0.5),
    );
    run(&mut map, 4000);
    assert_eq!(map.spells.strikes.len(), 7);
}

#[test]
fn the_bloom_greens_the_ground_heals_and_puts_out_the_fires() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    map.players.get_mut(&1).unwrap().health = 6;
    map.chunks.set_block(
        IVec3::new(2, 1, 1),
        BlockData::new(BlockId::Fire, BlockDirection::Front),
    );
    cast(
        &mut map,
        Spell::Glyph(Glyph::Bloom),
        false,
        Vec3::new(2.5, 1.0, 0.5),
    );
    run(&mut map, 1200);
    assert_eq!(block(&map, IVec3::new(2, 0, 0)), Some(BlockId::Grass));
    assert_eq!(
        block(&map, IVec3::new(2, 1, 1)).filter(|id| *id == BlockId::Fire),
        None
    );
    assert!(map.players[&1].health >= 10, "the caster healed too");
}

#[test]
fn a_gust_blows_the_creatures_in_front_away_and_not_those_behind() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let ahead = mob_at(&mut map, MobKind::Gnawer, Vec3::new(5.5, 1.0, 0.5));
    let behind = mob_at(&mut map, MobKind::Gnawer, Vec3::new(-5.5, 1.0, 0.5));
    cast(
        &mut map,
        Spell::Glyph(Glyph::Gust),
        false,
        Vec3::new(10.5, 2.6, 0.5),
    );
    run(&mut map, 50);
    assert!(
        map.mobs[&ahead].velocity.x > 5.0,
        "{:?}",
        map.mobs[&ahead].velocity
    );
    assert!(map.mobs[&behind].velocity.x.abs() < 0.1);
}

#[test]
fn a_wizard_tracing_in_a_thunderstorm_learns_the_storm() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let player = map.players.get_mut(&1).unwrap();
    player.inventory.inner.insert(
        0,
        shared::world::ItemStack {
            item_id: shared::world::ItemId::WizardStaff,
            item_type: shared::world::ItemId::WizardStaff.get_default_type(),
            nb: 1,
        },
    );
    player.in_storm = true;
    player.spellbook.tracing = true;
    run(&mut map, 3000);
    assert!(!map.players[&1].spellbook.known.contains(Glyph::Storm));
    run(&mut map, 1100);
    assert!(map.players[&1].spellbook.known.contains(Glyph::Storm));
    assert_eq!(map.spells.learned, [(1, Glyph::Storm)]);
}

impl ServerWorldMap {
    /// Lets the players hurt one another, as the spells of a duel do.
    fn spells_rules_pvp(&mut self) {
        self.duels.pvp = true;
    }
}

#[test]
fn the_ritual_of_the_shadow_step_takes_its_caster_home_and_that_of_the_storm_calls_it() {
    let mut map = floor();
    map.spawn = Vec3::new(30.5, 1.9, 30.5);
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let ritual = |map: &mut ServerWorldMap, glyph: Glyph, ritual: Ritual| {
        cast(map, Spell::Glyph(glyph), false, Vec3::new(4.5, 1.0, 0.5));
        map.spells.cast.last_mut().unwrap().ritual = Some((ritual, IVec3::new(0, 1, 0)));
    };
    ritual(&mut map, Glyph::Blink, Ritual::Home);
    run(&mut map, 500);
    assert_eq!(map.spells.seen.len(), 1);
    assert!(
        map.spells.seen[0].ritual.is_some(),
        "the clients see a ritual"
    );
    assert!(map.players[&1].position.distance(Vec3::new(0.5, 1.9, 0.5)) < 0.5);
    run(&mut map, 1500);
    assert!(
        map.players[&1].position.distance(map.spawn) < 0.5,
        "home: {:?}",
        map.players[&1].position
    );
    // no shadow step's wave, but its shadows where it left and arrived
    assert_eq!(
        map.spells
            .impacts
            .iter()
            .filter(|impact| impact.impact == Impact::Shadow)
            .count(),
        2
    );

    ritual(&mut map, Glyph::Storm, Ritual::StormCall);
    run(&mut map, 3000);
    assert_eq!(map.spells.skies, [Ritual::StormCall]);
    assert!(map.spells.strikes.is_empty(), "no lightning of the spell");
}

#[test]
fn every_spell_throws_an_orb_of_ether_and_none_hurts_it() {
    // each striking spell, on an orb on its way or where it was traced, 8 blocks ahead
    let spells = [
        (Spell::Spark, false),
        (Spell::Glyph(Glyph::Fire), false),
        (Spell::Glyph(Glyph::Fire), true),
        (Spell::Glyph(Glyph::Storm), false),
        (Spell::Glyph(Glyph::Gust), false),
        (Spell::Glyph(Glyph::Gust), true),
    ];
    for (spell, grand) in spells {
        let mut map = floor();
        player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
        let orb = mob_at(&mut map, MobKind::EtherOrb, Vec3::new(8.5, 1.0, 0.5));
        let target = Vec3::new(8.5, 1.0, 0.5);
        cast(&mut map, spell, grand, target);
        run(&mut map, 4000);
        let orb = map
            .mobs
            .get(&orb)
            .unwrap_or_else(|| panic!("{spell:?} {grand}: gone"));
        assert_eq!(orb.damage, 0, "{spell:?} {grand}: unhurt");
        assert_eq!(orb.hex.burning, 0, "{spell:?} {grand}: unburnt");
        assert_ne!(orb.velocity, Vec3::ZERO, "{spell:?} {grand}: thrown");
        assert_eq!(
            orb.touched.map(|(who, _)| who),
            Some(1),
            "{spell:?} {grand}: it knows its caster"
        );
    }
}

#[test]
fn a_rime_holds_an_orb_of_ether_where_it_is() {
    let mut map = floor();
    player_at(&mut map, 1, Vec3::new(0.5, 1.0, 0.5));
    let orb = mob_at(&mut map, MobKind::EtherOrb, Vec3::new(8.5, 1.0, 0.5));
    map.mobs.get_mut(&orb).unwrap().velocity = Vec3::new(0.0, 0.0, 5.0);
    cast(
        &mut map,
        Spell::Glyph(Glyph::Frost),
        false,
        Vec3::new(8.5, 1.0, 0.5),
    );
    run(&mut map, 600);
    let orb = &map.mobs[&orb];
    assert!(orb.hex.frozen > 0, "frozen");
    assert_eq!(orb.velocity.x, 0.0);
    assert_eq!(orb.velocity.z, 0.0);
}
