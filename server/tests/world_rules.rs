//! The rules of a world (`WorldRules`) and the adventure mode, on a server without a network
//! (`server::testing`): each rule off takes away what it rules, and a player in adventure
//! changes no block.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use server::testing::{send_input, tick_app, ServerWeather, SPAWN_INTERVAL_TICKS};
use server::{ServerTime, ServerWorldMap};
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::blocks::HIT_MS;
use shared::players::constants::EYE_HEIGHT;
use shared::players::game_mode::{DamageSource, GameMode, MAX_HEALTH, REGENERATION_TICKS};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{BlockId, ChunkMap, ItemId, ItemStack, WeatherKind, WorldRules};
use shared::DAY_DURATION_IN_TICKS;

const ID: u64 = 1;

/// A floor of `floor` whose top is at y = 0 under x, z in -80..80, the air above loaded up to
/// y = 15, and a player of `mode` standing on it at the origin.
fn world(floor: BlockId, mode: GameMode) -> ServerWorldMap {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-80, -16, -80), IVec3::new(79, 15, 79));
    chunks.set_underground(shared::world::depths::Underground::Shallow);
    chunks.fill_box(
        IVec3::new(-80, -16, -80),
        IVec3::new(79, -1, 79),
        BlockId::Stone,
    );
    chunks.fill_box(IVec3::new(-80, 0, -80), IVec3::new(79, 0, 79), floor);
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "rules".into(),
        chunks,
        ..Default::default()
    };
    let mut player = Player::new(ID, "p".into(), standing_at(1.0), Transform::default());
    player.game_mode = mode;
    world_map.players.insert(ID, player);
    world_map
}

/// The middle of a player whose feet are at `feet` over the origin.
fn standing_at(feet: f32) -> Vec3 {
    Vec3::new(0.5, feet + PLAYER_HEIGHT / 2.0, 0.5)
}

fn app_with(world_map: ServerWorldMap, rules: WorldRules) -> App {
    let mut app = tick_app(world_map, 1);
    app.insert_resource(rules);
    app
}

fn rules_without(rule: &str) -> WorldRules {
    let mut rules = WorldRules::default();
    assert!(rules.set(rule, false));
    rules
}

fn map(app: &App) -> &ServerWorldMap {
    app.world().resource::<ServerWorldMap>()
}

fn player(app: &App) -> &Player {
    &map(app).players[&ID]
}

fn player_mut(app: &mut App) -> &mut Player {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .into_inner()
        .players
        .get_mut(&ID)
        .unwrap()
}

/// `count` inputs of a tick each, holding `buttons`, looking down at the block under the
/// player, slot 0 selected, sent one per tick.
fn hold(app: &mut App, buttons: &[NetworkAction], count: u64) {
    let eye = player(app).position + Vec3::Y * EYE_HEIGHT;
    let camera = Transform::from_translation(eye).looking_at(eye + Vec3::NEG_Y, Vec3::Z);
    let start = player(app).last_input_processed;
    for time in 1..=count {
        send_input(
            app,
            ID,
            PlayerFrameInput {
                time_ms: start + time * HIT_MS,
                delta_ms: HIT_MS,
                inputs: buttons.iter().cloned().collect(),
                camera,
                ..Default::default()
            },
        );
        app.update();
    }
}

fn block_at(app: &App, at: IVec3) -> Option<BlockId> {
    map(app).chunks.get_block(at).map(|block| block.id)
}

#[test]
fn a_player_in_adventure_breaks_nothing_and_places_nothing() {
    let under = IVec3::new(0, 0, 0);
    for mode in [GameMode::Survival, GameMode::Adventure] {
        let mut app = app_with(world(BlockId::Dirt, mode), WorldRules::default());
        hold(&mut app, &[NetworkAction::LeftClick], 100);
        let broken = block_at(&app, under).is_none();
        assert_eq!(broken, mode == GameMode::Survival, "{mode:?}");

        // dirt in the hand, against the side of the floor block next to the player's
        let mut app = app_with(world(BlockId::Dirt, mode), WorldRules::default());
        player_mut(&mut app).inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::Dirt,
                item_type: ItemId::Dirt.get_default_type(),
                nb: 8,
            },
        );
        // the player stands on (0, 0, 0): looking down, it places against the top of it, which
        // is under itself; from a step aside, it places on (1, 1, 0)
        player_mut(&mut app).position = Vec3::new(1.5, 1.0 + PLAYER_HEIGHT / 2.0, 3.5);
        let eye = player(&app).position + Vec3::Y * EYE_HEIGHT;
        let target = Vec3::new(1.5, 1.0, 1.5);
        let camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        for time in 1..=10 {
            send_input(
                &mut app,
                ID,
                PlayerFrameInput {
                    time_ms: time * HIT_MS,
                    delta_ms: HIT_MS,
                    inputs: [NetworkAction::RightClick].into(),
                    camera,
                    ..Default::default()
                },
            );
            app.update();
        }
        let placed = block_at(&app, IVec3::new(1, 1, 1)).is_some();
        assert_eq!(placed, mode == GameMode::Survival, "{mode:?}");
        let left = player(&app)
            .inventory
            .inner
            .get(&0)
            .map_or(0, |stack| stack.nb);
        assert_eq!(
            left == 8,
            mode == GameMode::Adventure,
            "{mode:?}: {left} left"
        );
    }
}

#[test]
fn without_hunger_the_food_stays_full() {
    for rules in [WorldRules::default(), rules_without("hunger")] {
        let mut app = app_with(world(BlockId::Stone, GameMode::Survival), rules);
        player_mut(&mut app).food = 5;
        player_mut(&mut app).exhaustion = 3.9;
        app.update();
        let food = player(&app).food;
        if rules.hunger {
            assert_eq!(food, 5);
        } else {
            assert_eq!(food, shared::players::hunger::MAX_FOOD);
            assert_eq!(player(&app).exhaustion, 0.0);
        }
    }
}

#[test]
fn without_natural_regeneration_no_health_comes_back() {
    for rules in [WorldRules::default(), rules_without("natural_regen")] {
        let mut app = tick_app(
            world(BlockId::Stone, GameMode::Survival),
            REGENERATION_TICKS,
        );
        app.insert_resource(rules);
        player_mut(&mut app).health = 10;
        // the tick of the metabolism
        app.update();
        let health = player(&app).health;
        assert_eq!(health > 10, rules.natural_regen, "{health}");
        // starving still hurts
        player_mut(&mut app).food = 0;
        app.world_mut().resource_mut::<ServerTime>().0 = 2 * REGENERATION_TICKS;
        app.update();
        assert!(player(&app).health < health);
    }
}

#[test]
fn without_fall_damage_a_fall_hurts_nothing() {
    for rules in [WorldRules::default(), rules_without("fall_damage")] {
        let mut app = app_with(world(BlockId::Stone, GameMode::Survival), rules);
        // 12 blocks over the floor
        player_mut(&mut app).position = standing_at(13.0);
        hold(&mut app, &[], 60);
        assert!(player(&app).position.y < 3.0, "it fell");
        let health = player(&app).health;
        assert_eq!(health == MAX_HEALTH, !rules.fall_damage, "{health}");
    }
}

#[test]
fn without_item_drops_nothing_falls_and_the_dead_keep_their_inventory() {
    for rules in [WorldRules::default(), rules_without("item_drops")] {
        let mut app = app_with(world(BlockId::Dirt, GameMode::Survival), rules);
        hold(&mut app, &[NetworkAction::LeftClick], 100);
        assert!(block_at(&app, IVec3::ZERO).is_none());
        // on the ground, or picked up by the player who stands there
        let dropped = map(&app).dropped_items.positions().count();
        let picked = player(&app).inventory.inner.len();
        assert_eq!(
            dropped + picked > 0,
            rules.item_drops,
            "{dropped} items, {picked} picked"
        );

        let mut app = app_with(world(BlockId::Stone, GameMode::Survival), rules);
        let dirt = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 3,
        };
        player_mut(&mut app).inventory.inner.insert(4, dirt);
        player_mut(&mut app).hurt(MAX_HEALTH, DamageSource::Void);
        app.update();
        let kept = player(&app).inventory.inner.get(&4).copied();
        assert_eq!(kept.is_some(), !rules.item_drops, "{kept:?}");
        let dropped = map(&app).dropped_items.positions().count();
        assert_eq!(dropped > 0, rules.item_drops);
    }
}

#[test]
fn with_keep_inventory_the_dead_keep_their_inventory_and_the_blocks_still_drop() {
    let mut keep = WorldRules::default();
    assert!(!keep.keep_inventory, "off by default");
    assert!(keep.set("keep_inventory", true));
    for rules in [WorldRules::default(), keep] {
        let mut app = app_with(world(BlockId::Dirt, GameMode::Survival), rules);
        hold(&mut app, &[NetworkAction::LeftClick], 100);
        assert!(block_at(&app, IVec3::ZERO).is_none());
        let dropped = map(&app).dropped_items.positions().count();
        let picked = player(&app).inventory.inner.len();
        assert!(dropped + picked > 0, "{dropped} items, {picked} picked");

        let mut app = app_with(world(BlockId::Stone, GameMode::Survival), rules);
        let dirt = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 3,
        };
        player_mut(&mut app).inventory.inner.insert(4, dirt);
        player_mut(&mut app).experience.level = 5;
        player_mut(&mut app).hurt(MAX_HEALTH, DamageSource::Void);
        app.update();
        let kept = player(&app).inventory.inner.get(&4).copied();
        assert_eq!(kept.is_some(), rules.keep_inventory, "{kept:?}");
        let level = player(&app).experience.level;
        assert_eq!(level == 5, rules.keep_inventory, "level {level}");
        let dropped = map(&app).dropped_items.positions().count();
        assert_eq!(dropped > 0, !rules.keep_inventory);
    }
}

#[test]
fn without_mob_spawning_no_hostile_comes_by_itself() {
    for rules in [WorldRules::default(), rules_without("mob_spawning")] {
        let mut app = app_with(world(BlockId::Grass, GameMode::Survival), rules);
        // the nights of open plains, which bring stumplings
        for i in 1..=200 {
            app.world_mut().resource_mut::<ServerTime>().0 = i * SPAWN_INTERVAL_TICKS;
            app.update();
        }
        let hostiles = map(&app)
            .mobs
            .values()
            .filter(|mob| mob.kind.is_hostile())
            .count();
        assert_eq!(hostiles > 0, rules.mob_spawning, "{hostiles} hostiles");
        if !rules.mob_spawning {
            assert!(map(&app).mobs.is_empty());
        }
    }
}

#[test]
fn without_the_daylight_cycle_the_day_stands_still() {
    let start = DAY_DURATION_IN_TICKS + 100;
    let mut app = tick_app(world(BlockId::Stone, GameMode::Survival), start);
    app.insert_resource(rules_without("daylight_cycle"));
    for _ in 0..20 {
        app.update();
    }
    assert_eq!(map(&app).day_frozen_at, Some(start));
    assert_eq!(map(&app).day_tick(start + 20), start);
    // the clock of the server goes on
    let now = app.world().resource::<ServerTime>().0;
    assert_eq!(now, start + 20);

    // and the day goes on from where it stood, on the next day
    app.insert_resource(WorldRules::default());
    app.update();
    assert_eq!(map(&app).day_frozen_at, None);
    let now = app.world().resource::<ServerTime>().0;
    assert_eq!(now % DAY_DURATION_IN_TICKS, 101);
    assert!(now > start + 20);
}

#[test]
fn without_weather_the_weather_stays_as_it_is() {
    for rules in [WorldRules::default(), rules_without("weather")] {
        let mut app = app_with(world(BlockId::Stone, GameMode::Survival), rules);
        {
            let mut weather = app.world_mut().resource_mut::<ServerWeather>();
            weather.kind = WeatherKind::Clear;
            weather.ticks_left = 1;
        }
        for _ in 0..3 {
            app.update();
        }
        let weather = app.world().resource::<ServerWeather>();
        let changed = weather.kind != WeatherKind::Clear || weather.ticks_left > 1;
        assert_eq!(changed, rules.weather, "{weather:?}");
    }
}
