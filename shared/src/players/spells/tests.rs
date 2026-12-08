use super::*;
use crate::{
    players::{blocks::CallerType, game_mode::GameMode, simulation::simulate_player_actions},
    world::{BlockId, ItemStack},
};
use bevy::prelude::Transform;

const FLOOR_TOP: f32 = 64.0;

/// A stone floor from y = 60 to 63 over x and z in -40..=40.
fn world() -> ChunkMap {
    let mut world = ChunkMap::with_loaded_region(IVec3::new(-48, 16, -48), IVec3::new(47, 111, 47));
    world.fill_box(
        IVec3::new(-40, 60, -40),
        IVec3::new(40, 63, 40),
        BlockId::Stone,
    );
    world
}

/// A survival player standing on the floor at x = z = 0.5, holding `item` in its first slot.
fn holding(item: ItemId) -> Player {
    let mut player = Player::new(
        1,
        "wizard".into(),
        Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5),
        Transform::default(),
    );
    player.game_mode = GameMode::Survival;
    player.on_ground = true;
    player.inventory.inner.insert(
        0,
        ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: 1,
        },
    );
    player
}

/// An input of `ms` casting `spell` along `aim`, from the eyes of `player`.
fn casting(player: &Player, spell: Spell, grand: bool, aim: Vec3, ms: u64) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: ms,
        time_ms: 1000,
        camera: Transform::from_translation(player.position + Vec3::Y * 0.7),
        cast: Some(SpellCast {
            spell,
            grand,
            precision: 1.0,
            aim,
            recast: false,
        }),
        ..Default::default()
    }
}

/// Lets `ms` pass for `player`, by inputs of 50 ms doing nothing.
fn wait(player: &mut Player, world: &mut ChunkMap, ms: u64) {
    for _ in 0..ms / 50 {
        let input = PlayerFrameInput {
            delta_ms: 50,
            ..Default::default()
        };
        simulate_player_actions(player, world, &input, CallerType::Server);
    }
}

#[test]
fn a_firebolt_cast_with_a_staff_costs_its_ether_and_goes_where_it_was_traced() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    let aim = Vec3::new(1.0, -1.0, 0.0).normalize();
    let input = casting(&player, Spell::Glyph(Glyph::Fire), false, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    let cast = outcome.spells.cast.expect("cast");
    assert_eq!(cast.spell, Spell::Glyph(Glyph::Fire));
    // it meets the floor about 1.6 blocks away
    assert!((cast.target.y - FLOOR_TOP).abs() < 0.1, "{:?}", cast.target);
    assert_eq!(cast.block, Some(IVec3::new(2, 63, 0)));
    assert!((cast.power - 1.15).abs() < 1e-4);
    let cost = Spell::Glyph(Glyph::Fire).cost(false);
    assert!((player.spellbook.ether - (MAX_ETHER - cost)).abs() < 1e-3);
}

#[test]
fn without_a_staff_nothing_is_cast() {
    let mut world = world();
    let mut player = holding(ItemId::Stick);
    let input = casting(&player, Spell::Glyph(Glyph::Fire), false, Vec3::X, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert_eq!(outcome.spells.cast, None);
    assert_eq!(player.spellbook.ether, MAX_ETHER);
}

#[test]
fn a_glyph_not_learned_is_refused_until_its_tablet_is_read() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    let frost = |player: &Player| casting(player, Spell::Glyph(Glyph::Frost), false, Vec3::X, 16);
    let input = frost(&player);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert_eq!(outcome.spells.cast, None);
    // the tablet in the second slot, read by a right click
    player.inventory.inner.insert(
        1,
        ItemStack {
            item_id: ItemId::FrostTablet,
            item_type: ItemId::FrostTablet.get_default_type(),
            nb: 1,
        },
    );
    let read = PlayerFrameInput {
        delta_ms: 16,
        hotbar_slot: 1,
        inputs: [NetworkAction::RightClick].into(),
        ..Default::default()
    };
    let outcome = simulate_player_actions(&mut player, &mut world, &read, CallerType::Server);
    assert_eq!(outcome.spells.learned, Some(Glyph::Frost));
    assert!(
        !player.inventory.inner.contains_key(&1),
        "the tablet crumbles"
    );
    let input = frost(&player);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert!(outcome.spells.cast.is_some());
}

#[test]
fn the_ether_comes_back_after_a_rest_and_a_cast_without_enough_is_refused() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.ether = 20.0;
    let grand = casting(&player, Spell::Glyph(Glyph::Fire), true, Vec3::X, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &grand, CallerType::Server);
    assert_eq!(outcome.spells.cast, None, "a meteor costs more than 20");
    let small = casting(&player, Spell::Glyph(Glyph::Fire), false, Vec3::X, 16);
    assert!(
        simulate_player_actions(&mut player, &mut world, &small, CallerType::Server)
            .spells
            .cast
            .is_some()
    );
    let left = player.spellbook.ether;
    // nothing comes back while the ether rests, then it does
    wait(&mut player, &mut world, 1000);
    assert!((player.spellbook.ether - left).abs() < 1e-3);
    wait(&mut player, &mut world, 250);
    wait(&mut player, &mut world, 1000);
    assert!(player.spellbook.ether > left + ETHER_REGEN * 0.9);
}

#[test]
fn the_staff_rests_between_two_glyphs() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    let input = casting(&player, Spell::Glyph(Glyph::Gust), false, Vec3::X, 16);
    assert!(
        simulate_player_actions(&mut player, &mut world, &input, CallerType::Server)
            .spells
            .cast
            .is_some()
    );
    assert_eq!(
        simulate_player_actions(&mut player, &mut world, &input, CallerType::Server)
            .spells
            .cast,
        None
    );
    wait(&mut player, &mut world, 400);
    assert!(
        simulate_player_actions(&mut player, &mut world, &input, CallerType::Server)
            .spells
            .cast
            .is_some()
    );
}

#[test]
fn a_shadow_step_takes_the_caster_toward_the_spot_traced_no_further_than_its_reach() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    player.game_mode = GameMode::Creative;
    // traced on the floor 10 blocks ahead
    let eyes = player.position + Vec3::Y * 0.7;
    let spot = Vec3::new(10.5, FLOOR_TOP, 0.5);
    let input = casting(
        &player,
        Spell::Glyph(Glyph::Blink),
        false,
        (spot - eyes).normalize(),
        16,
    );
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    let (from, to) = outcome
        .spells
        .cast
        .and_then(|cast| cast.stepped)
        .expect("stepped");
    assert!(to.x - from.x > 8.0, "{from:?} -> {to:?}");
    assert!(player.position.x > 8.0);
    assert!(
        player.position.y >= FLOOR_TOP + 0.85,
        "above the floor: {:?}",
        player.position
    );
    // far away, it stops at its reach
    let mut player = holding(ItemId::WizardStaff);
    player.game_mode = GameMode::Creative;
    let input = casting(&player, Spell::Glyph(Glyph::Blink), false, Vec3::X, 16);
    simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert!(
        (player.position.x - 0.5 - BLINK_REACH).abs() < 0.6,
        "{:?}",
        player.position
    );
}

#[test]
fn an_updraft_traced_at_the_feet_rises_under_the_caster_and_far_rises_there() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.known.insert(Glyph::Lift);
    let down = casting(
        &player,
        Spell::Glyph(Glyph::Lift),
        false,
        Vec3::new(0.1, -1.0, 0.0).normalize(),
        16,
    );
    let outcome = simulate_player_actions(&mut player, &mut world, &down, CallerType::Server);
    let column = outcome
        .spells
        .cast
        .and_then(|cast| cast.raised)
        .expect("raised");
    assert!(
        (column.base - Vec3::new(0.5, FLOOR_TOP, 0.5)).length() < 0.2,
        "{:?}",
        column.base
    );
    wait(&mut player, &mut world, 400);
    let far = (Vec3::new(12.5, FLOOR_TOP, 0.5) - (player.position + Vec3::Y * 0.7)).normalize();
    let input = casting(&player, Spell::Glyph(Glyph::Lift), true, far, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    let column = outcome
        .spells
        .cast
        .and_then(|cast| cast.raised)
        .expect("raised");
    assert!((column.base.x - 12.5).abs() < 0.3, "{:?}", column.base);
    assert_eq!(column.height, LIFT_HEIGHT.1);
}

#[test]
fn in_creative_every_glyph_is_known_and_costs_nothing() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    player.game_mode = GameMode::Creative;
    let input = casting(&player, Spell::Glyph(Glyph::Storm), true, Vec3::X, 16);
    assert!(
        simulate_player_actions(&mut player, &mut world, &input, CallerType::Server)
            .spells
            .cast
            .is_some()
    );
    assert_eq!(player.spellbook.ether, MAX_ETHER);
}

#[test]
fn a_spell_traced_on_a_lake_stops_at_its_surface() {
    let mut world = world();
    world.fill_box(IVec3::new(3, 61, -3), IVec3::new(9, 63, 3), BlockId::Water);
    let from = Vec3::new(0.5, FLOOR_TOP + 1.6, 0.5);
    let (point, cell) = target(&world, from, Vec3::new(1.0, -0.4, 0.0).normalize(), REACH);
    assert_eq!(cell.map(|c| c.y), Some(63));
    assert!(point.y > 63.0 && point.y < 64.0, "{point:?}");
}

#[test]
fn the_ember_sceptre_holds_more_ether_and_gets_it_back_faster() {
    let mut world = world();
    let mut staff = holding(ItemId::WizardStaff);
    let mut sceptre = holding(ItemId::EmberSceptre);
    // the staff stays at its most, the sceptre fills up past it
    wait(&mut staff, &mut world, 3000);
    wait(&mut sceptre, &mut world, 3000);
    assert_eq!(staff.spellbook.ether, MAX_ETHER);
    assert!(
        sceptre.spellbook.ether > MAX_ETHER,
        "{}",
        sceptre.spellbook.ether
    );
    // spent alike, the sceptre's comes back faster
    staff.spellbook.ether = 10.0;
    sceptre.spellbook.ether = 10.0;
    wait(&mut staff, &mut world, 2000);
    wait(&mut sceptre, &mut world, 2000);
    assert!(sceptre.spellbook.ether > staff.spellbook.ether + 5.0);
    // and what the sceptre holds beyond a staff's is kept with a staff in hand
    sceptre.spellbook.ether = SCEPTRE_ETHER;
    sceptre.inventory.inner.get_mut(&0).unwrap().item_id = ItemId::WizardStaff;
    wait(&mut sceptre, &mut world, 500);
    assert_eq!(sceptre.spellbook.ether, SCEPTRE_ETHER);
}

/// Raises the eight rune stones of a circle about the cell `centre`.
fn circle(world: &mut ChunkMap, centre: IVec3) {
    for (x, z) in RITUAL_STONES {
        world.set_block(
            centre + IVec3::new(x, 0, z),
            crate::world::BlockData::new(BlockId::RuneStone, crate::world::BlockDirection::Front),
        );
    }
}

#[test]
fn a_glyph_of_a_ritual_traced_in_a_circle_of_rune_stones_casts_the_ritual() {
    let mut world = world();
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.known = GlyphSet::ALL;
    let aim = Vec3::new(1.0, -0.3, 0.0).normalize();
    // without the circle, a shadow step
    let input = casting(&player, Spell::Glyph(Glyph::Blink), false, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert_eq!(outcome.spells.cast.and_then(|cast| cast.ritual), None);

    // in the circle, one stone a block higher: the ritual, no step, most of the ether
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.known = GlyphSet::ALL;
    circle(&mut world, IVec3::new(0, 64, 0));
    world.set_block(
        IVec3::new(4, 65, 4),
        crate::world::BlockData::new(BlockId::RuneStone, crate::world::BlockDirection::Front),
    );
    world.remove_block(IVec3::new(4, 64, 4));
    assert_eq!(
        ritual_circle(&world, player.position - Vec3::Y * 0.9),
        Some(IVec3::new(0, 64, 0))
    );
    let before = player.position;
    let input = casting(&player, Spell::Glyph(Glyph::Blink), true, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    let cast = outcome.spells.cast.expect("cast");
    assert_eq!(cast.ritual, Some((Ritual::Home, IVec3::new(0, 64, 0))));
    assert!(!cast.grand);
    assert_eq!(cast.stepped, None);
    assert!(player.position.distance(before) < 0.1);
    assert!((player.spellbook.ether - (MAX_ETHER - RITUAL_COST)).abs() < 1e-3);

    // the updraft's: a beacon in the middle of the circle
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.known = GlyphSet::ALL;
    let input = casting(&player, Spell::Glyph(Glyph::Lift), false, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    let column = outcome
        .spells
        .cast
        .and_then(|cast| cast.raised)
        .expect("beacon");
    assert_eq!(column.height, BEACON_HEIGHT);
    assert_eq!(column.base, Vec3::new(0.5, 64.0, 0.5));

    // the fire has none: a firebolt
    let mut player = holding(ItemId::WizardStaff);
    let input = casting(&player, Spell::Glyph(Glyph::Fire), false, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert_eq!(outcome.spells.cast.and_then(|cast| cast.ritual), None);

    // nor without enough ether
    let mut player = holding(ItemId::WizardStaff);
    player.spellbook.known = GlyphSet::ALL;
    player.spellbook.ether = RITUAL_COST - 1.0;
    let input = casting(&player, Spell::Glyph(Glyph::Storm), false, aim, 16);
    let outcome = simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
    assert_eq!(outcome.spells.cast, None);
}
