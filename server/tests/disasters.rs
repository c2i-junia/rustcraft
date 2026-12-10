//! The natural disasters (`server::disasters`) on a server without a network
//! (`server::testing`): `/disaster` starts one ahead of its author, at most three at once,
//! `stop` settles them, leaving no lava; a tornado tears blocks off only within its footprint,
//! never more in a tick than the edit stream's budget.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use server::disasters::edits::BUDGET;
use server::disasters::Order;
use server::testing::tick_app;
use server::ServerWorldMap;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::disasters::{DisasterKind, Phase};
use shared::world::{BlockId, ChunkMap};

const ID: u64 = 1;
/// The half side of the world loaded, in blocks.
const HALF: i32 = 160;

/// A floor of stone under a layer of dirt and one of leaves, its top at y = 2, the air above it
/// loaded, a player standing at the origin and looking along +x.
fn world() -> ServerWorldMap {
    let mut chunks = ChunkMap::with_loaded_region(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 47, HALF - 1),
    );
    chunks.fill_box(
        IVec3::new(-HALF, -16, -HALF),
        IVec3::new(HALF - 1, 0, HALF - 1),
        BlockId::Stone,
    );
    chunks.fill_box(
        IVec3::new(-HALF, 1, -HALF),
        IVec3::new(HALF - 1, 1, HALF - 1),
        BlockId::Dirt,
    );
    chunks.fill_box(
        IVec3::new(-HALF, 2, -HALF),
        IVec3::new(HALF - 1, 2, HALF - 1),
        BlockId::OakLeaves,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "disasters".into(),
        chunks,
        ..Default::default()
    };
    let feet = Vec3::new(0.5, 3.0 + PLAYER_HEIGHT / 2.0, 0.5);
    let player = Player::new(ID, "Ada".into(), feet, Transform::default());
    world_map.players.insert(ID, player);
    world_map
}

fn map(app: &App) -> &ServerWorldMap {
    app.world().resource::<ServerWorldMap>()
}

fn order(app: &mut App, order: Order) {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .disasters
        .request(ID, order, Vec3::new(0.5, 3.0, 0.5), Vec3::X);
    app.update();
}

fn tornado(app: &mut App, distance: u32) {
    order(
        app,
        Order::Start {
            kind: DisasterKind::Tornado,
            power: Some(3),
            distance: Some(distance),
            seconds_in: None,
        },
    );
}

#[test]
fn a_tornado_starts_ahead_of_its_author_and_stop_settles_it() {
    let mut app = tick_app(world(), 1);
    tornado(&mut app, 60);
    let specs: Vec<_> = map(&app).disasters.specs().copied().collect();
    assert_eq!(specs.len(), 1);
    assert!(
        specs[0].origin.x > 30,
        "not ahead of its author: {}",
        specs[0].origin
    );
    assert!(map(&app).chunks.disasters.get(specs[0].id).is_some());
    order(&mut app, Order::Stop);
    assert_eq!(map(&app).disasters.specs().count(), 0);
    assert!(map(&app).chunks.disasters.is_empty());
}

#[test]
fn a_fourth_disaster_is_refused() {
    let mut app = tick_app(world(), 1);
    for _ in 0..4 {
        tornado(&mut app, 60);
    }
    assert_eq!(
        map(&app).disasters.specs().count(),
        shared::world::disasters::MAX_ACTIVE
    );
}

#[test]
fn a_tornado_tears_only_within_its_footprint_and_never_beyond_the_budget_of_a_tick() {
    let mut app = tick_app(world(), 1);
    tornado(&mut app, 50);
    let spec = *map(&app).disasters.specs().next().unwrap();
    let active = map(&app).chunks.disasters.get(spec.id).unwrap().clone();
    let peak = spec.phase_start(Phase::Peak);
    let top = |app: &App| -> Vec<Option<BlockId>> {
        let chunks = &map(app).chunks;
        let mut cells = Vec::new();
        for x in -HALF..HALF {
            for z in -HALF..HALF {
                for y in 1..=2 {
                    cells.push(chunks.get_block(IVec3::new(x, y, z)).map(|block| block.id));
                }
            }
        }
        cells
    };
    let mut before = top(&app);
    let mut torn = 0;
    // up to 20 s into its peak
    let ticks = ((peak + 20.0) * 20.0) as usize;
    for _ in 0..ticks {
        app.update();
        let after = top(&app);
        let mut changed = 0;
        for (index, (a, b)) in before.iter().zip(&after).enumerate() {
            if a == b {
                continue;
            }
            changed += 1;
            let column = index / 2;
            let x = -HALF + (column as i32 / (2 * HALF));
            let z = -HALF + (column as i32 % (2 * HALF));
            assert!(
                active.in_footprint(Vec3::new(x as f32 + 0.5, 2.0, z as f32 + 0.5)),
                "({x}, {z}) changed outside the footprint"
            );
        }
        assert!(changed <= BUDGET, "{changed} changes in one tick");
        torn += changed;
        before = after;
    }
    assert!(torn > 0, "the tornado tore nothing off");
}

/// The cells of lava, sources and flowing, in the box around `centre`, `reach` blocks across
/// each way.
fn lava(app: &App, centre: IVec3, reach: i32) -> usize {
    let chunks = &map(app).chunks;
    let mut count = 0;
    for x in centre.x - reach..=centre.x + reach {
        for z in centre.z - reach..=centre.z + reach {
            for y in -16..48 {
                let block = chunks.get_block(IVec3::new(x, y, z));
                if block.is_some_and(|block| block.id == BlockId::Lava) {
                    count += 1;
                }
            }
        }
    }
    count
}

#[test]
fn an_eruption_started_at_its_peak_raises_its_cone_and_stop_leaves_no_lava() {
    let mut app = tick_app(world(), 1);
    let power = 1;
    let probe = shared::world::disasters::DisasterSpec {
        id: shared::world::disasters::DisasterId(0),
        kind: DisasterKind::Eruption,
        seed: 0,
        origin: IVec3::ZERO,
        heading: bevy::math::Vec2::X,
        power,
        start_tick: 0,
    };
    let peak = probe.phase_start(Phase::Peak);
    order(
        &mut app,
        Order::Start {
            kind: DisasterKind::Eruption,
            power: Some(u32::from(power)),
            distance: Some(60),
            seconds_in: Some(peak as u32 + 15),
        },
    );
    let spec = *map(&app).disasters.specs().next().unwrap();
    let cone = shared::world::disasters::eruption::Cone::of(&spec);
    // 20 s on: the cone stands, lava runs down it
    for _ in 0..400 {
        app.update();
    }
    let flank = spec.origin + IVec3::X * (cone.crater_radius * 1.6) as i32;
    let top = (0..48)
        .rev()
        .find(|&y| {
            map(&app)
                .chunks
                .get_block(IVec3::new(flank.x, y, flank.z))
                .is_some_and(|block| {
                    block.id.get_visibility() == shared::world::BlockTransparency::Solid
                })
        })
        .unwrap();
    assert!(top > spec.origin.y + 8, "the flank stands at {top} only");
    let reach = cone.base_radius as i32 + 8;
    assert!(lava(&app, spec.origin, reach) > 0, "no lava runs");
    // settled: its lava cools at once, none of it ran off on its own down the cone (the flow
    // forgets it at a restart: it would stay molten for good)
    order(&mut app, Order::Stop);
    assert_eq!(lava(&app, spec.origin, reach), 0, "lava left");
    for _ in 0..200 {
        app.update();
    }
    assert_eq!(lava(&app, spec.origin, reach), 0, "lava came back");
}

#[test]
fn a_tsunami_with_no_sea_within_reach_is_refused() {
    let mut app = tick_app(world(), 1);
    order(
        &mut app,
        Order::Start {
            kind: DisasterKind::Tsunami,
            power: None,
            distance: None,
            seconds_in: None,
        },
    );
    assert!(map(&app).disasters.specs().next().is_none());
}

#[test]
fn a_stopped_eruption_leaves_no_block_without_support_nor_fire_on_its_bombs() {
    let mut app = tick_app(world(), 1);
    // strong, and started in its rise: its bombs fall on a cone still growing
    order(
        &mut app,
        Order::Start {
            kind: DisasterKind::Eruption,
            power: Some(4),
            distance: Some(60),
            seconds_in: Some(60),
        },
    );
    for _ in 0..400 {
        app.update();
    }
    order(&mut app, Order::Stop);
    for _ in 0..200 {
        app.update();
    }
    let chunks = &map(&app).chunks;
    let mut floating = Vec::new();
    let mut fires = Vec::new();
    for x in -HALF..HALF {
        for z in -HALF..HALF {
            for y in -15..47 {
                let pos = IVec3::new(x, y, z);
                let under = pos - IVec3::Y;
                if chunks.get_block(pos).is_none()
                    || !chunks.is_chunk_loaded(shared::world::global_block_to_chunk_pos(&under))
                {
                    continue;
                }
                let on_fire = chunks.get_block(pos).map(|block| block.id) == Some(BlockId::Fire);
                match chunks.get_block(under).map(|block| block.id) {
                    // a fire with nothing under it goes out on its own
                    None if !on_fire => floating.push(pos),
                    Some(BlockId::Magma) if on_fire => fires.push(pos),
                    _ => {}
                }
            }
        }
    }
    assert!(
        floating.is_empty(),
        "blocks with air under them: {floating:?}"
    );
    assert!(fires.is_empty(), "fires left on magma: {fires:?}");
}
