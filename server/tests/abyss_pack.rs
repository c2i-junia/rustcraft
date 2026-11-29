//! The Abyss pack (`data/content/abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Each test copies the content files of the game and of
//! the pack, with the pack's built `.wasm`, into a temporary assets folder. The `.wasm` are built
//! by `just build-mods`, which `just test` and `just check` run first.

use std::collections::HashMap;

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use server::WorldGenerator;
use shared::messages::{ClientToServerMessage, PlayerFrameInput, ServerToClientMessage};
use shared::world::{well_surface, BlockHitbox, BlockId, Chunk};

mod pack_harness;
use pack_harness::*;

const SEED: u32 = 7;

/// A game folder with the Abyss, and the centre column of its shaft at y 0.
fn abyss() -> (tempfile::TempDir, shared::GameFolderPaths, IVec3) {
    let (tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let centre = locate(&paths, SEED, "abyss").with_y(0);
    (tmp, paths, centre)
}

/// The chunks of a generator, each generated once.
struct Chunks<'a> {
    generator: &'a WorldGenerator,
    chunks: HashMap<IVec3, Chunk>,
}

impl<'a> Chunks<'a> {
    fn new(generator: &'a WorldGenerator) -> Self {
        Self {
            generator,
            chunks: HashMap::new(),
        }
    }

    /// The block at `at`, `None` for air.
    fn block(&mut self, at: IVec3) -> Option<BlockId> {
        let pos = at.div_euclid(IVec3::splat(16));
        let generator = self.generator;
        let chunk = self
            .chunks
            .entry(pos)
            .or_insert_with(|| generator.generate_chunk(pos));
        chunk.get(at.rem_euclid(IVec3::splat(16))).map(|b| b.id)
    }
}

fn is_liquid(block: Option<BlockId>) -> bool {
    matches!(
        block,
        Some(BlockId::Water | BlockId::Lava | BlockId::Kelp | BlockId::Seagrass)
    )
}

#[test]
fn locate_abyss_points_at_a_mouth_800_to_1100_blocks_out() {
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let top = locate(&paths, SEED, "abyss");
    assert_eq!(top.y, 72);
    let d = top.xz().as_vec2().length();
    assert!((799.0..=1101.0).contains(&d), "{d}");
}

#[test]
fn the_shaft_is_open_from_the_sky_to_a_lake_on_rootstone() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let at = |d: IVec3| centre + d;
    for y in [200, 60, 0, -64, -128, -251] {
        assert_eq!(block_at(&generator, at(IVec3::new(0, y, 0))), None, "{y}");
    }
    assert_eq!(
        block_at(&generator, at(IVec3::new(0, -253, 0))),
        Some(named("water"))
    );
    assert_eq!(
        block_at(&generator, at(IVec3::new(0, -256, 0))),
        Some(named("abyss_rootstone"))
    );
    assert_eq!(
        block_at(&generator, at(IVec3::new(0, -257, 0))),
        Some(BlockId::Bedrock)
    );
    assert_eq!(
        block_at(&generator, at(IVec3::new(340, -100, 0))),
        Some(BlockId::Bedrock)
    );
}

#[test]
fn two_generations_of_the_seed_make_the_same_chunks() {
    let (_tmp, paths, centre) = abyss();
    let (first, second) = (generator(&paths, SEED), generator(&paths, SEED));
    // the 2 by 2 by 2 chunks around the point
    let base = (centre + IVec3::new(150, -8, 0) - IVec3::splat(8)).div_euclid(IVec3::splat(16));
    for dx in 0..2 {
        for dy in 0..2 {
            for dz in 0..2 {
                let pos = base + IVec3::new(dx, dy, dz);
                let (a, b) = (first.generate_chunk(pos), second.generate_chunk(pos));
                for x in 0..16 {
                    for y in 0..16 {
                        for z in 0..16 {
                            let local = IVec3::new(x, y, z);
                            assert_eq!(
                                a.get(local).map(|b| b.id),
                                b.get(local).map(|b| b.id),
                                "at {}",
                                pos * 16 + local
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn locate_abyss_points_at_the_middle_of_the_carved_shaft() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let water = Some(named("water"));
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let at = |r: i32| centre + IVec3::new(dx * r, -254, dz * r);
        assert_eq!(block_at(&generator, at(125)), water, "{dx} {dz}");
        assert_ne!(block_at(&generator, at(156)), water, "{dx} {dz}");
    }
}

#[test]
fn no_liquid_of_the_engine_stands_within_four_blocks_of_the_air() {
    let (_tmp, paths, centre) = abyss();
    let (modded, plain) = (generator(&paths, SEED), WorldGenerator::new(SEED));
    let (mut pack, mut engine) = (Chunks::new(&modded), Chunks::new(&plain));
    // the chunk columns that the 8 compass directions cross from r 140 to r 240
    let mut columns = Vec::new();
    for k in 0..8 {
        let direction = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4);
        for r in 140..=240 {
            let at = centre.xz() + (direction * r as f32).round().as_ivec2();
            let column = at.div_euclid(IVec2::splat(16));
            if !columns.contains(&column) {
                columns.push(column);
            }
        }
    }
    let carved = |pack: &mut Chunks, engine: &mut Chunks, at: IVec3| {
        pack.block(at).is_none() && engine.block(at).is_some()
    };
    let mut liquids = 0;
    for column in &columns {
        for cy in -4..=4 {
            for x in 0..16 {
                for y in 0..16 {
                    for z in 0..16 {
                        let at = IVec3::new(column.x, cy, column.y) * 16 + IVec3::new(x, y, z);
                        if !(is_liquid(pack.block(at)) && is_liquid(engine.block(at))) {
                            continue;
                        }
                        liquids += 1;
                        for axis in [IVec3::X, IVec3::Y, IVec3::Z] {
                            for d in (-4..=4).filter(|&d| d != 0) {
                                let near = at + axis * d;
                                assert!(
                                    !carved(&mut pack, &mut engine, near),
                                    "the liquid at {at} is {d} from the air at {near}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    println!("{} chunk columns, {liquids} liquid cells", columns.len());
}

#[test]
fn the_pack_is_not_disabled_after_300_chunks() {
    let (_tmp, paths, centre) = abyss();
    let (generator, mut mods) = generator_and_mods(&paths, SEED);
    let middle = centre.div_euclid(IVec3::splat(16));
    for cy in [-16, -8, 3] {
        for cx in -5..5 {
            for cz in -5..5 {
                generator.generate_chunk(IVec3::new(middle.x + cx, cy, middle.z + cz));
            }
        }
    }
    let notices = mods.take_notices();
    assert!(
        !notices.iter().any(|notice| {
            notice.text.starts_with("Mod abyss disabled")
                || notice.text.starts_with("Mod abyss not loaded")
        }),
        "{notices:?}"
    );
}

/// The centre of the shaft of seed 7, and a fresh game folder with the Abyss, whose world was
/// never started.
fn fresh_abyss() -> (tempfile::TempDir, shared::GameFolderPaths, IVec3) {
    let (_located, _, centre) = abyss();
    let (tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    (tmp, paths, centre)
}

#[test]
fn the_first_player_to_join_is_sent_the_sky_well_and_the_place_of_locate() {
    let (_tmp, paths, centre) = fresh_abyss();
    let (mut client, server) = join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.0, 80.0, 0.0));
    let (wells, names) = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => {
            Some((answer.sky_wells.clone(), answer.mod_names.clone()))
        }
        _ => None,
    });
    client.exit(server);
    // the chat completes `/locate abyss`
    assert_eq!(names.places, ["abyss"]);
    assert_eq!(wells.len(), 1);
    // 641 columns across, on the grid of 8
    assert!(
        (81..=82).contains(&wells[0].size.x) && (81..=82).contains(&wells[0].size.y),
        "{}",
        wells[0].size
    );
    assert_eq!(well_surface(&wells, centre.x, centre.z), Some(-256));
    assert_eq!(well_surface(&wells, centre.x + 300, centre.z + 300), None);
}

#[test]
fn a_player_at_the_bottom_of_the_shaft_is_not_taken_back_to_the_spawn() {
    let (_tmp, paths, centre) = fresh_abyss();
    let (mut client, server) =
        join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.5, -249.0, 0.5));
    let last = 40;
    let frames = (1..=last)
        .map(|time_ms| PlayerFrameInput {
            time_ms,
            delta_ms: 100,
            ..Default::default()
        })
        .collect();
    client.send(ClientToServerMessage::PlayerInputs(frames));
    let position = client.wait_for("the answer to the last input", |m| match m {
        ServerToClientMessage::PlayerUpdate(u) if u.last_ack_time == last => {
            Some(u.movement.position)
        }
        _ => None,
    });
    client.exit(server);
    // the fall limit of -114 took it back to the spawn
    assert!(position.y < -240.0, "{position}");
}

/// A world started once with the Abyss remembers its floor of -256: started again without its
/// `worldgen.wasm` (not built, or built for another API), a player saved deep in the shaft stays
/// where it is.
#[test]
fn a_world_keeps_the_floor_of_the_abyss_when_started_without_its_worldgen() {
    let (_tmp, paths, centre) = fresh_abyss();
    let (client, server) = join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.0, 80.0, 0.0));
    client.exit(server);
    let worldgen = paths.assets_folder_path.join("content/abyss/worldgen.wasm");
    std::fs::remove_file(worldgen).unwrap();

    let (mut client, server) =
        join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.5, -249.0, 0.5));
    let last = 40;
    let frames = (1..=last)
        .map(|time_ms| PlayerFrameInput {
            time_ms,
            delta_ms: 100,
            ..Default::default()
        })
        .collect();
    client.send(ClientToServerMessage::PlayerInputs(frames));
    let position = client.wait_for("the answer to the last input", |m| match m {
        ServerToClientMessage::PlayerUpdate(u) if u.last_ack_time == last => {
            Some(u.movement.position)
        }
        _ => None,
    });
    client.exit(server);
    // the fall limit of the engine's floor, -114, took it back to the spawn
    assert!(position.y < -240.0, "{position}");
}

#[test]
fn the_site_keeps_264_blocks_from_the_lair() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let lair = generator.lair().expect("the lair of seed 7").centre;
    let (dx, dz) = ((centre.x - lair.x).abs(), (centre.z - lair.z).abs());
    let gap = f64::from((dx - 36).max(0)).hypot(f64::from((dz - 36).max(0)));
    assert!(gap >= 264.0, "{gap} from the lair at {lair}");
}

/// A liana or hanging roots can hang across a gallery's mouth: a player walks through them.
#[test]
fn lianas_and_hanging_roots_are_walked_through() {
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let _content = generator(&paths, SEED);
    for name in ["abyss_liana", "abyss_hanging_roots"] {
        assert_eq!(named(name).get_hitbox(), BlockHitbox::None, "{name}");
    }
}

/// Hanging leaves are leaves (the depths and the spawns take a block with a sapling for one),
/// but no jungle's: what they sometimes hold is a hanging leaf.
#[test]
fn hanging_leaves_hold_no_jungle_sapling() {
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let _content = generator(&paths, SEED);
    assert_eq!(
        named("abyss_hanging_leaves").sapling(),
        shared::world::ItemId::from_name("abyss_hanging_leaves")
    );
}
