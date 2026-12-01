//! The Abyss pack (`data/content/abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Each test copies the content files of the game and of
//! the pack, with the pack's built `.wasm`, into a temporary assets folder. The `.wasm` are built
//! by `just build-mods`, which `just test` and `just check` run first.

use std::collections::HashMap;

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use server::WorldGenerator;
use shared::messages::{ClientToServerMessage, PlayerFrameInput, ServerToClientMessage};
use shared::world::{well_surface, BlockHitbox, BlockId, Chunk, Veil};

mod pack_harness;
use pack_harness::*;

const SEED: u32 = 7;

/// A game folder with the Abyss, and the centre column of its shaft at y 0.
fn abyss() -> (tempfile::TempDir, shared::GameFolderPaths, IVec3) {
    let (tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let centre = locate(&paths, SEED, "abyss").with_y(0);
    (tmp, paths, centre)
}

/// A column of the shaft that no needle stands in, at y 0: the nearest to the centre, 30 to 60
/// out, whose cells at y -128 and -251 are air. The needles stand down to the floor and widen
/// under the Veil, le Doigt's over the centre column itself in most worlds. Its x and z are 4
/// past a multiple of 8, where the sky well is sampled.
fn open_column(generator: &WorldGenerator, centre: IVec3) -> IVec3 {
    let mut columns: Vec<IVec2> = (-60..=60)
        .flat_map(|x| (-60..=60).map(move |z| centre.xz() + IVec2::new(x, z)))
        .filter(|at| at.x.rem_euclid(8) == 4 && at.y.rem_euclid(8) == 4)
        .filter(|at| (30.0..=60.0).contains(&(*at - centre.xz()).as_vec2().length()))
        .collect();
    columns.sort_by_key(|at| ((*at - centre.xz()).length_squared(), at.x, at.y));
    let column = columns
        .into_iter()
        .find(|at| {
            [-128, -251]
                .iter()
                .all(|&y| block_at(generator, IVec3::new(at.x, y, at.y)).is_none())
        })
        .expect("a column of the shaft with no needle 30 to 60 from the centre");
    IVec3::new(column.x, 0, column.y)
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
    assert_eq!(top.y, 80);
    let d = top.xz().as_vec2().length();
    assert!((799.0..=1101.0).contains(&d), "{d}");
}

#[test]
fn the_shaft_is_open_from_the_sky_to_a_lake_on_rootstone() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    // over the Veil, the centre column is open; the needles widen under it
    for y in [200, 60, 0] {
        assert_eq!(block_at(&generator, centre.with_y(y)), None, "{y}");
    }
    let open = open_column(&generator, centre);
    let at = |d: IVec3| open + d;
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
    let at = |d: IVec3| centre + d;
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
    // the lake reaches within 170 of the centre in the four directions, where no needle
    // stands, and stops before 300, at the wall
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let at = |r: i32| centre + IVec3::new(dx * r, -254, dz * r);
        assert!(
            (0..=170).any(|r| block_at(&generator, at(r)) == water),
            "{dx} {dz}"
        );
        assert_ne!(block_at(&generator, at(300)), water, "{dx} {dz}");
    }
}

#[test]
fn no_liquid_of_the_engine_stands_within_four_blocks_of_the_air() {
    let (_tmp, paths, centre) = abyss();
    let (modded, plain) = (generator(&paths, SEED), WorldGenerator::new(SEED));
    let (mut pack, mut engine) = (Chunks::new(&modded), Chunks::new(&plain));
    // the chunk columns that the 8 compass directions cross from r 140 to the edge of the
    // region, 340 out: the wall and the lip, the rivers' gorges out to their ends
    let mut columns = Vec::new();
    for k in 0..8 {
        let direction = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4);
        for r in 140..=340 {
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
    // from y -64 to 111, over the highest ground of the lip
    for column in &columns {
        for cy in -4..=6 {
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

/// Whether any of the cells within `reach` blocks of `at` (a cube) is `block`.
fn near(chunks: &mut Chunks, at: IVec3, reach: i32, block: BlockId) -> bool {
    (-reach..=reach).any(|dx| {
        (-reach..=reach).any(|dy| {
            (-reach..=reach).any(|dz| chunks.block(at + IVec3::new(dx, dy, dz)) == Some(block))
        })
    })
}

/// A staircase of bracket fungus goes down the wall: from under the lip to over the Veil, each
/// shelf of the first one has its bracket within 3 blocks of its wall point. The shelves' places
/// are as the pack's example `plan` prints them for seed 7 (first and last of staircase 0, from
/// the centre), as `the_lip_has_a_cascade_and_the_vire_a_floor` takes the Vire's.
#[test]
fn a_staircase_of_brackets_goes_down_the_wall() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let bracket = named("abyss_bracket");
    for (dx, y, dz) in [(-81, 72, 171), (-81, -36, 184)] {
        let shelf = centre + IVec3::new(dx, y, dz);
        assert!(near(&mut chunks, shelf, 3, bracket), "a bracket by {shelf}");
    }
}

/// La Vieille's nest on le Doigt, as `plan` prints it for seed 7: the woven nest around it, a
/// wyvern egg on its floor, and a lantern fruit pod hanging under the giant's crown.
#[test]
fn le_doigt_has_its_nest_its_eggs_and_its_fruits() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let floor = centre + IVec3::new(32, 103, 30);
    assert!(near(&mut chunks, floor, 3, named("abyss_nest")), "the nest");
    assert!(
        near(&mut chunks, floor, 2, named("abyss_wyvern_egg")),
        "an egg"
    );
    let pod = Some(named("abyss_lantern_fruit_pod"));
    let pods = (-20..=20)
        .flat_map(|dx| (-20..=20).map(move |dz| (dx, dz)))
        .flat_map(|(dx, dz)| (-6..=30).map(move |dy| floor + IVec3::new(dx, dy, dz)))
        .filter(|&at| chunks.block(at) == pod)
        .count();
    assert!(pods >= 8, "{pods} lantern fruit pods");
}

/// The three rivers fall from the lip as curtains of cascade, still falling at y 0, and the
/// Vire, the path cut in the wall, starts from the lip on a floor of hewn stone.
#[test]
fn the_lip_has_a_cascade_and_the_vire_a_floor() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let cascade = Some(named("abyss_cascade"));
    // the rays, a 1200th of a turn apart, with a cascade at y 0 from 170 to 280 out (the
    // needles' pools spill nearer the centre): three runs of them, a river each
    let rays = 1200;
    let falls: Vec<bool> = (0..rays)
        .map(|k| {
            let direction = Vec2::from_angle(k as f32 * std::f32::consts::TAU / rays as f32);
            (170..=280).any(|r| {
                let at = centre.xz() + (direction * r as f32).round().as_ivec2();
                chunks.block(IVec3::new(at.x, 0, at.y)) == cascade
            })
        })
        .collect();
    let runs = (0..rays)
        .filter(|&k| falls[k] && !falls[(k + rays - 1) % rays])
        .count();
    assert_eq!(runs, 3);
    // the Vire's first floor, as the pack's example `plan` prints it for seed 7: a change of the
    // shape that moves the Vire moves it, and `data/content/abyss/mod/common/examples/plan.rs`
    // says how to print it again (`ABYSS_SEED=7` for the ground file)
    let start = centre + IVec3::new(22, 79, 197);
    assert_eq!(chunks.block(start), Some(named("hewn_stone")));
    for y in 1..=4 {
        assert_eq!(
            chunks.block(start + IVec3::Y * y),
            None,
            "{y} over the floor"
        );
    }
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
    // 681 columns across, on the grid of 8
    assert_eq!(wells[0].size, IVec2::splat(86));
    // the Veil, from y -40 down to -90, and its flock
    assert_eq!(
        wells[0].veil,
        Some(Veil {
            top: -40,
            bottom: -90,
            flock: 60
        })
    );
    let open = open_column(&generator(&paths, SEED), centre);
    assert_eq!(well_surface(&wells, open.x, open.z), Some(-256));
    assert_eq!(well_surface(&wells, centre.x + 300, centre.z + 300), None);
}

#[test]
fn a_player_at_the_bottom_of_the_shaft_is_not_taken_back_to_the_spawn() {
    let (_tmp, paths, centre) = fresh_abyss();
    let open = open_column(&generator(&paths, SEED), centre);
    let (mut client, server) = join_at(&paths, SEED, open.as_vec3() + Vec3::new(0.5, -249.0, 0.5));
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
    let open = open_column(&generator(&paths, SEED), centre);
    let (client, server) = join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.0, 80.0, 0.0));
    client.exit(server);
    let worldgen = paths.assets_folder_path.join("content/abyss/worldgen.wasm");
    std::fs::remove_file(worldgen).unwrap();

    let (mut client, server) = join_at(&paths, SEED, open.as_vec3() + Vec3::new(0.5, -249.0, 0.5));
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
fn the_site_keeps_350_blocks_from_the_lair() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let lair = generator.lair().expect("the lair of seed 7").centre;
    let (dx, dz) = ((centre.x - lair.x).abs(), (centre.z - lair.z).abs());
    let gap = f64::from((dx - 36).max(0)).hypot(f64::from((dz - 36).max(0)));
    assert!(gap >= 350.0, "{gap} from the lair at {lair}");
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

/// The content of the game and of every pack, read from the files as a game reads them. No
/// wasm is built or run: these tests check the pack's content files alone.
fn pack_content() -> shared::content::Content {
    shared::content::Content::load_packs(&source_content().join("rustcraft"), None)
        .expect("the content files load")
        .0
}

/// The bracket fungus takes a fall, the cliff beard is climbed like a ladder, and neither is
/// the other.
#[test]
fn the_bracket_cushions_and_the_beard_is_climbed() {
    use shared::content::BlockFlags;
    let content = pack_content();
    let flags = |name: &str| {
        content
            .block(
                content
                    .block_named(name)
                    .unwrap_or_else(|| panic!("the block {name}")),
            )
            .flags
    };
    assert!(flags("abyss_bracket").contains(BlockFlags::CUSHION));
    assert!(!flags("abyss_bracket").contains(BlockFlags::CLIMB));
    assert!(flags("abyss_cliff_beard").contains(BlockFlags::CLIMB));
    assert!(!flags("abyss_cliff_beard").contains(BlockFlags::CUSHION));
}

/// One leaning log is four leaning planks, on a grid of one cell.
#[test]
fn a_leaning_log_makes_four_planks() {
    use shared::world::Ingredient;
    let content = pack_content();
    let log = content
        .item_named("abyss_leaning_log")
        .expect("the log's item");
    let planks = content
        .item_named("abyss_leaning_planks")
        .expect("the planks' item");
    let recipe = content
        .crafting
        .recipes
        .iter()
        .find(|recipe| recipe.output == planks)
        .expect("a recipe for the planks");
    assert_eq!(recipe.nb, 4);
    assert_eq!(recipe.cells, vec![Some(Ingredient::Item(log))]);
}

/// The leaning planks are planks: every recipe that takes `#planks` takes them.
#[test]
fn the_leaning_planks_join_the_planks_tag() {
    let content = pack_content();
    let planks = content
        .item_named("abyss_leaning_planks")
        .expect("the planks' item");
    let tag = content
        .crafting
        .tags
        .iter()
        .find(|tag| tag.name == "planks")
        .expect("the planks tag");
    assert!(tag.members.contains(&planks));
}

/// The four creatures of the precipice fly, with the healths, boxes, speeds, strikes and drops
/// of the spec; each has its model, its three clips and its sounds.
#[test]
fn the_pack_defines_its_four_creatures() {
    use shared::world::{hostiles::Strike, LootCount};
    let content = pack_content();
    let strike = |damage, reach, knock_back| Strike {
        damage,
        reach,
        cooldown: 40,
        knock_back,
    };
    let scale = content.item_named("abyss_wyvern_scale").expect("the scale");
    let silk = content.item_named("abyss_parasol_silk").expect("the silk");
    #[rustfmt::skip]
    let kinds = [
        ("abyss_wyvern", 30, [2.4, 1.4, 2.4], 8.0, Some(strike(2, 2.5, 1.6)), Some((scale, 1, 2)), "AbyssWyvern"),
        ("abyss_matriarch", 90, [3.2, 1.8, 3.2], 7.0, Some(strike(4, 3.5, 2.2)), Some((scale, 4, 6)), "AbyssMatriarch"),
        ("abyss_swift", 2, [0.5, 0.3, 0.5], 10.0, None, None, "AbyssSwift"),
        ("abyss_parasol", 4, [1.2, 1.2, 1.2], 1.2, None, Some((silk, 1, 2)), "AbyssParasol"),
    ];
    for (name, health, size, speed, strike, drop, model) in kinds {
        let kind = content
            .mob_named(name)
            .unwrap_or_else(|| panic!("the mob {name}"));
        let props = content.mob(kind);
        assert!(props.flies, "{name} flies");
        assert_eq!(props.health, health, "{name}");
        assert_eq!(props.size, size, "{name}");
        assert_eq!(props.walk_speed, speed, "{name}");
        assert_eq!(props.strike, strike, "{name}");
        let drops: Vec<_> = props
            .drops
            .iter()
            .map(|loot| (loot.item, loot.count))
            .collect();
        let wanted: Vec<_> = drop
            .map(|(item, min, max)| (item, LootCount::Range(min, max)))
            .into_iter()
            .collect();
        assert_eq!(drops, wanted, "{name}");
        assert_eq!(props.model, format!("models/animated/{model}.glb"));
        assert_eq!(
            props.clips,
            [
                shared::content::MobClip::Attack,
                shared::content::MobClip::Idle,
                shared::content::MobClip::Walk
            ]
        );
        assert_eq!(props.sounds, name);
        let data = source_content().parent().expect("data").to_path_buf();
        assert!(data.join(&props.model).is_file(), "{name}'s model");
        for sound in ["cry1", "cry2", "hurt"] {
            let path = data.join(format!("sounds/mob/{name}/{sound}.ogg"));
            assert!(path.is_file(), "{}", path.display());
        }
    }
}

/// Not a check: writes the engine's ground around the Abyss of the seed `ABYSS_SEED` (7 by
/// default) to the file `ABYSS_GROUND`, for the pack's example `plan`, which prints the key points
/// of its shape (`data/content/abyss/mod/common/examples/plan.rs` says how).
#[test]
#[ignore = "writes the ground for the plan example: ABYSS_GROUND=<file> [ABYSS_SEED=<seed>]"]
fn the_ground_around_the_abyss() {
    let path = std::env::var("ABYSS_GROUND").expect("ABYSS_GROUND, the file to write");
    let seed = std::env::var("ABYSS_SEED").map_or(SEED, |seed| seed.parse().unwrap());
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let centre = locate(&paths, seed, "abyss");
    println!("/locate abyss of seed {seed}: {centre}");
    let generator = WorldGenerator::new(seed);
    let half = 360;
    let mut words = vec![seed as i32, centre.x, centre.z, half];
    for x in -half..=half {
        for z in -half..=half {
            let shape = generator.terrain().column_shape(centre.x + x, centre.z + z);
            words.push(shape.height);
        }
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    std::fs::write(path, bytes).unwrap();
}
