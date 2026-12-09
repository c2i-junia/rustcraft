//! The Abyss pack (`assets/content/abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Each test copies the content files of the game and of
//! the pack, with the pack's built `.wasm`, into a temporary assets folder. The `.wasm` are built
//! by `just build-mods`, which `just test` and `just check` run first.

use std::collections::HashMap;

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use bevy::transform::components::Transform;
use server::mods::{ModEvent, ModLimits, Mods};
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{content, install, Content};
use shared::messages::{ClientToServerMessage, PlayerFrameInput, ServerToClientMessage};
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::liquid::{flow_step, FALLING_LEVEL, WATER};
use shared::world::{
    well_surface, BlockData, BlockHitbox, BlockId, Chunk, ChunkMap, MobIntent, Veil,
};

use crate::pack_harness;
use pack_harness::*;

const SEED: u32 = 7;

/// A game folder with the Abyss, whose world was never started, and the centre column of its
/// shaft at y 0.
fn abyss() -> (tempfile::TempDir, shared::GameFolderPaths, IVec3) {
    let (tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    (tmp, paths, abyss_top().with_y(0))
}

/// Where `/locate abyss` puts the Abyss in the world of `SEED`, asked of the pack's mod in this
/// process, once, as a server asks it: a server started for each test only to ask it took
/// seconds. `locate_abyss_points_at_a_mouth_800_to_1100_blocks_out` checks that a real server
/// answers the same.
fn abyss_top() -> IVec3 {
    static TOP: std::sync::OnceLock<IVec3> = std::sync::OnceLock::new();
    *TOP.get_or_init(|| {
        let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
        let content = paths.assets_folder_path.join("content");
        let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
        install(loaded);
        let settings = shared::world::WorldGenSettings::default();
        let mut mods = Mods::start_with(Some(&content), untimed_limits(), SEED, &settings);
        mods.locate("abyss", IVec3::ZERO, &mut ServerWorldMap::default())
            .flatten()
            .expect("the shaft")
    })
}

/// The Veil the pack's worldgen declares in its sky well, asked of the pack's mod in this process,
/// once: the tests read its heights here, never a copy of the pack's `VEIL_TOP`, so that a Veil
/// made thicker or moved breaks none of them.
fn veil() -> Veil {
    static VEIL: std::sync::OnceLock<Veil> = std::sync::OnceLock::new();
    *VEIL.get_or_init(|| {
        abyss_top();
        let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
        let (_, mods) = generator_and_mods(&paths, SEED);
        let wells = mods.sky_wells();
        let veils: Vec<Veil> = wells.iter().filter_map(|well| well.veil).collect();
        let [veil] = veils[..] else {
            panic!("one Veil in the sky wells: {veils:?}");
        };
        veil
    })
}

/// The top of the Veil, as a height of a mob.
fn veil_top() -> f32 {
    f32::from(veil().top)
}

/// A column of the shaft that no needle stands in, at y 0: the nearest to the centre, 35 out
/// at most, in the plunge pool at the bottom of the shaft, whose cells at y -128 and -251 are
/// air. The needles stand down to the floor and widen under the Veil, le Doigt's over the
/// centre column itself in most worlds. Its x and z are 4 past a multiple of 8, where the sky
/// well is sampled.
fn open_column(generator: &WorldGenerator, centre: IVec3) -> IVec3 {
    let mut columns: Vec<IVec2> = (-35..=35)
        .flat_map(|x| (-35..=35).map(move |z| centre.xz() + IVec2::new(x, z)))
        .filter(|at| at.x.rem_euclid(8) == 4 && at.y.rem_euclid(8) == 4)
        .filter(|at| (*at - centre.xz()).as_vec2().length() <= 35.0)
        .collect();
    columns.sort_by_key(|at| ((*at - centre.xz()).length_squared(), at.x, at.y));
    let column = columns
        .into_iter()
        .find(|at| {
            [-128, -251]
                .iter()
                .all(|&y| block_at(generator, IVec3::new(at.x, y, at.y)).is_none())
        })
        .expect("a column of the plunge pool with no needle, 35 from the centre at most");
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
        self.data(at).map(|b| b.id)
    }

    /// The block at `at` with its level and direction, `None` for air.
    fn data(&mut self, at: IVec3) -> Option<BlockData> {
        let pos = at.div_euclid(IVec3::splat(16));
        let generator = self.generator;
        let chunk = self
            .chunks
            .entry(pos)
            .or_insert_with(|| generator.generate_chunk(pos));
        chunk.get(at.rem_euclid(IVec3::splat(16))).copied()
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
    // what the other tests take for the answer of `/locate abyss`
    assert_eq!(top, abyss_top());
    assert_eq!(top.y, 80);
    let d = top.xz().as_vec2().length();
    assert!((799.0..=1101.0).contains(&d), "{d}");
}

#[test]
fn the_shaft_is_open_from_the_sky_to_the_plunge_pool() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    // over the Veil, the centre column is open; the needles widen under it
    for y in [200, 60, 0] {
        assert_eq!(block_at(&generator, centre.with_y(y)), None, "{y}");
    }
    // a dive from the rim ends in 4 of water, on the grass (or moss) of the plunge pool, over
    // the engine's bedrock
    let open = open_column(&generator, centre);
    let at = |d: IVec3| open + d;
    for y in [200, 60, 0, -64, -128, -251] {
        assert_eq!(block_at(&generator, at(IVec3::new(0, y, 0))), None, "{y}");
    }
    for y in -255..=-252 {
        assert_eq!(
            block_at(&generator, at(IVec3::new(0, y, 0))),
            Some(named("water")),
            "{y}"
        );
    }
    let bottom = block_at(&generator, at(IVec3::new(0, -256, 0)));
    assert!(
        [Some(named("grass")), Some(named("moss"))].contains(&bottom),
        "{bottom:?}"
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
    // the top of the Lagoon's water (its plunge pool and channels) reaches within 170 of the
    // centre in the four directions, and stops before 300, at the wall
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let at = |r: i32| centre + IVec3::new(dx * r, -252, dz * r);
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

/// A thread that generates every chunk of the chunk columns around the shaft, shell after shell
/// as the server asks them, fills the columns its instance keeps with all their cells, as a
/// player at the rim does: the pack's memory stays within the engine's budget
/// (`ModLimits::worldgen_bytes`). The columns of 48 chunk columns near the shaft, read whole,
/// and the shape took about 35 MiB, past the 32 MiB a worldgen had.
#[test]
fn the_pack_is_not_disabled_after_every_chunk_near_the_shaft() {
    let (_tmp, paths, centre) = abyss();
    let (generator, mut mods) = generator_and_mods(&paths, SEED);
    let middle = centre.div_euclid(IVec3::splat(16));
    // from the deep floor (y -816) to the top of the region (y 255)
    let (bottom, top) = (-51, 15);
    let reach: i32 = 4;
    for shell in 0..=reach {
        for cx in -shell..=shell {
            for cz in -shell..=shell {
                if cx.abs().max(cz.abs()) == shell {
                    for cy in bottom..=top {
                        generator.generate_chunk(IVec3::new(middle.x + cx, cy, middle.z + cz));
                    }
                }
            }
        }
    }
    let notices = mods.take_notices();
    assert!(
        !notices
            .iter()
            .any(|notice| notice.text.starts_with("Mod abyss disabled")),
        "{notices:?}"
    );
}

#[test]
#[ignore = "a timing, for a quiet machine: cargo test -p server --test it -- --ignored abyss_pack::init"]
fn the_gameplay_init_takes_under_400_ms() {
    // the engine's budget is 2000 ms (`ModLimits::load_ms`), which a loaded server can take
    // several times as long to reach; in this test build, the init takes 40 to 85 ms on seeds 0
    // to 4 and 7 (260 to 410 ms when it planned the whole shape and read every candidate site's
    // ground whole), most of it reading the ground for the site
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let (_, mut world_map) = pack_and_world(&paths, IVec3::ZERO, IVec3::ZERO);
    let content = paths.assets_folder_path.join("content");
    let limits = ModLimits {
        load_ms: 400,
        ..ModLimits::default()
    };
    for seed in [0, 1, 4, 7] {
        let settings = shared::world::WorldGenSettings::default();
        let mut mods = Mods::start_with(Some(&content), limits, seed, &settings);
        let notices = mods.take_notices();
        assert!(notices.is_empty(), "seed {seed}: {notices:?}");
        let shaft = mods.locate("abyss", IVec3::ZERO, &mut world_map).flatten();
        assert!(shaft.is_some(), "seed {seed}: the shaft");
    }
}

#[test]
#[ignore = "a timing, for a quiet machine: cargo test -p server --test it -- --ignored abyss_pack::worldgen_load"]
fn the_worldgen_load_takes_under_its_budget() {
    // the engine's budget, 2000 ms (`ModLimits::load_ms`), for the instance, the init that plans
    // the whole shape, and the sky well (`surface` every 8 blocks over the region); in this test
    // build, the load takes 680 to 800 ms on seeds 0, 1, 4, 7 and 42 (about 110 of it the well's),
    // and up to half as long again with the rest of the suite running beside
    // it: the other tests leave the mods untimed (`untimed_limits`)
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let packs = paths.assets_folder_path.join("content");
    for seed in [0, 1, 4, 7, 42] {
        let generator = WorldGenerator::new(seed);
        let settings = shared::world::WorldGenSettings::default();
        let mut mods = Mods::start_with(Some(&packs), ModLimits::default(), seed, &settings);
        let worldgen = mods.worldgen(
            generator.terrain().clone(),
            seed,
            generator.underground().bottom(),
            server::mods::reserved_of(&generator),
        );
        assert!(worldgen.is_some(), "seed {seed}: the Abyss's worldgen");
        let notices = mods.take_notices();
        assert!(notices.is_empty(), "seed {seed}: {notices:?}");
    }
}

/// Whether any of the cells within `reach` blocks of `at` (a cube) is `block`.
fn near(chunks: &mut Chunks, at: IVec3, reach: i32, block: BlockId) -> bool {
    (-reach..=reach).any(|dx| {
        (-reach..=reach).any(|dy| {
            (-reach..=reach).any(|dz| chunks.block(at + IVec3::new(dx, dy, dz)) == Some(block))
        })
    })
}

/// A staircase of bracket fungus goes down the wall, from under the lip to just over the Veil,
/// and not into it. The first staircase of seed 7 (as the pack's example `plan` prints it, from
/// the centre) stands about (-80, 175) out: the brackets are looked for in a box around it, from
/// the Veil's bottom up to the lip, the Veil's heights read from the pack's sky well. The bug
/// this caught: brackets that stopped short of the Veil, or went down into it.
#[test]
fn a_staircase_of_brackets_goes_down_the_wall_to_the_veil() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let bracket = Some(named("abyss_bracket"));
    let (top, veil) = (abyss_top().y, veil());
    let heights: Vec<i32> = (-110..=-50)
        .flat_map(|dx| (145..=215).map(move |dz| (dx, dz)))
        .flat_map(|(dx, dz)| {
            (i32::from(veil.bottom)..=top).map(move |y| centre + IVec3::new(dx, y, dz))
        })
        .filter(|&at| chunks.block(at) == bracket)
        .map(|at| at.y)
        .collect();
    let (Some(&lowest), Some(&highest)) = (heights.iter().min(), heights.iter().max()) else {
        panic!("no bracket on the wall");
    };
    let veil_top = i32::from(veil.top);
    assert!(lowest > veil_top, "a bracket at y {lowest}, in the Veil");
    assert!(
        lowest <= veil_top + 16,
        "the lowest bracket at y {lowest}, far over the Veil"
    );
    assert!(
        highest >= top - 16,
        "the highest bracket at y {highest}, far under the lip"
    );
}

/// La Vieille's nest on le Doigt, as `plan` prints it for seed 7: the woven nest around it, a
/// wyvern egg on its floor, and a lantern fruit pod hanging under the giant's crown.
#[test]
fn le_doigt_has_its_nest_its_eggs_and_its_fruits() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let floor = centre + IVec3::new(27, 103, 28);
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

/// The three rivers fall from the lip as curtains of real water, still falling at y 0, and the
/// Vire, the path cut in the wall, starts from the lip on a floor of hewn stone.
#[test]
fn the_lip_has_its_falls_and_the_vire_a_floor() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let falling = Some((BlockId::Water, FALLING_LEVEL));
    // the rays, a 1200th of a turn apart, with falling water at y 0 from 170 to 280 out (the
    // needles' pools spill nearer the centre), each looked at every quarter of a block, so that
    // none passes through a fall a block thick: three runs of them, a river each (a run going on
    // past a gap of 15 rays or less, where a cradle or a needle stands in the curtain)
    let rays = 1200;
    let falls: Vec<bool> = (0..rays)
        .map(|k| {
            let direction = Vec2::from_angle(k as f32 * std::f32::consts::TAU / rays as f32);
            (170 * 4..=280 * 4).any(|r| {
                let at = centre.xz() + (direction * r as f32 / 4.0).round().as_ivec2();
                let cell = chunks.data(IVec3::new(at.x, 0, at.y));
                cell.map(|b| (b.id, b.level)) == falling
            })
        })
        .collect();
    let runs = (0..rays)
        .filter(|&k| falls[k] && (1..=16).all(|d| !falls[(k + rays - d) % rays]))
        .count();
    assert_eq!(runs, 3);
    // the Vire's first floor, as the pack's example `plan` prints it for seed 7: a change of the
    // shape that moves the Vire moves it, and `assets/content/abyss/mod/common/examples/plan.rs`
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

/// Each river's curtain falls into the first basin of its stair, which holds still water: under
/// the curtain, falling water down to the pool, which it plunges into, 7 of water at y -98 to
/// -104 and travertine under it, and a fall from the basin's notch beside it. The places are as
/// the pack's example `plan` prints them for seed 7 (`basins of river`), as
/// `the_lip_has_its_falls_and_the_vire_a_floor` takes the Vire's.
#[test]
fn each_curtain_falls_into_a_basin_of_still_water() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let water = |level: u8| Some((BlockId::Water, level));
    for ((x, z), sheet) in [
        ((-140, 167), (-149, 157)),
        ((-10, -234), (-22, -229)),
        ((107, 189), (116, 179)),
    ] {
        let at = |y: i32| centre + IVec3::new(x, y, z);
        let mut cell = |at: IVec3| chunks.data(at).map(|b| (b.id, b.level));
        for y in -98..=-90 {
            assert_eq!(cell(at(y)), water(FALLING_LEVEL), "{}", at(y));
        }
        for y in -104..=-99 {
            assert_eq!(cell(at(y)), water(0), "{}", at(y));
        }
        assert_eq!(
            chunks.block(at(-105)),
            Some(named("abyss_travertine")),
            "{}",
            at(-105)
        );
        let sheet = centre + IVec3::new(sheet.0, -102, sheet.1);
        assert_eq!(
            chunks.data(sheet).map(|b| (b.id, b.level)),
            water(FALLING_LEVEL),
            "{sheet}"
        );
    }
}

/// The falls are water at rest, as the game's flow leaves it: around river 0's curtain and the
/// first basin under it, and down le Doigt's chain of falls and vasques to under the Veil, a
/// step of the flow (`flow_step`) changes no cell of the chunks the pack generates. What the
/// pack's `falls::tests` checks of its shape, here against the game's own rules and content.
#[test]
fn the_falls_are_water_at_rest() {
    let (_tmp, paths, centre) = abyss();
    let generator = generator(&paths, SEED);
    // the places as the pack's example `plan` prints them for seed 7: the curtain at (-140,
    // 167), its first basin's water at y -98 to -104; le Doigt at (27, 35), its top 104, its
    // notch toward the centre
    for (lo, hi) in [
        (IVec3::new(-152, -108, 152), IVec3::new(-128, 74, 180)),
        (IVec3::new(-14, -60, -12), IVec3::new(36, 105, 44)),
    ] {
        let (lo, hi) = (centre + lo, centre + hi);
        let mut map = ChunkMap::default();
        let chunk = |at: IVec3| at.div_euclid(IVec3::splat(16));
        let (c0, c1) = (chunk(lo) - IVec3::ONE, chunk(hi) + IVec3::ONE);
        for x in c0.x..=c1.x {
            for y in c0.y..=c1.y {
                for z in c0.z..=c1.z {
                    let pos = IVec3::new(x, y, z);
                    map.insert_chunk(pos, generator.generate_chunk(pos));
                }
            }
        }
        let (mut falling, mut unrest) = (0, Vec::new());
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let at = IVec3::new(x, y, z);
                    let block = map.get_block(at);
                    falling += usize::from(
                        block.is_some_and(|b| b.id == BlockId::Water && b.level == FALLING_LEVEL),
                    );
                    if let Some(change) = flow_step(&map, at, WATER) {
                        unrest.push((at - centre, block.map(|b| (b.id, b.level)), change));
                    }
                }
            }
        }
        assert!(
            unrest.is_empty(),
            "{lo}..{hi}: {} cells not at rest, from the centre: {:?}",
            unrest.len(),
            &unrest[..unrest.len().min(8)]
        );
        assert!(
            falling > 100,
            "{lo}..{hi}: {falling} cells of falling water"
        );
    }
}

#[test]
fn the_first_player_to_join_is_sent_the_sky_well_and_the_place_of_locate() {
    let (_tmp, paths, centre) = abyss();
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
    // the well spans the shaft: its centre is in it
    let well = &wells[0];
    let from_min = centre.xz() - well.min;
    assert!(
        from_min.cmpge(IVec2::ZERO).all()
            && from_min
                .cmplt(well.size * shared::world::SKY_WELL_STEP)
                .all(),
        "the centre {centre} out of the well from {} of {} cells",
        well.min,
        well.size
    );
    // the Veil sent is the pack's, a sea of clouds as deep as the engine draws one, under the
    // lip, with a flock the engine allows
    let sent = well.veil.expect("the Veil");
    assert_eq!(sent, veil());
    assert!(sent.top - sent.bottom >= Veil::LEAST_DEPTH, "{sent:?}");
    assert!(i32::from(sent.top) < abyss_top().y, "{sent:?}");
    assert!((1..=Veil::MOST_BIRDS).contains(&sent.flock), "{sent:?}");
    // an open column of the shaft goes down under the Veil; far out of it, the engine's ground
    let open = open_column(&generator(&paths, SEED), centre);
    let surface = well_surface(&wells, open.x, open.z).expect("the open column's surface");
    assert!(
        surface < i32::from(sent.bottom),
        "the open column's surface at y {surface}"
    );
    assert_eq!(well_surface(&wells, centre.x + 300, centre.z + 300), None);
}

/// The deep under the Lagoon (`docs/rfcs/inverted-forest.md`): the zones sent with the sky
/// well, la Fenêtre's column pulling onto its side within the forest's cavern pulling up, and the
/// gravity crystals of the window's bays, each facing the block that holds it.
#[test]
fn la_fenetre_has_its_zones_and_its_crystals_face_their_holders() {
    use shared::gravity::Gravity;
    use shared::world::crystals::Crystal;
    use shared::world::ZoneGravity;
    let (_tmp, paths, centre) = abyss();
    let (mut client, server) = join_at(&paths, SEED, centre.as_vec3() + Vec3::new(0.0, 80.0, 0.0));
    let wells = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => Some(answer.sky_wells.clone()),
        _ => None,
    });
    client.exit(server);
    let zones = &wells[0].zones;
    assert_eq!(zones.len(), 5, "{zones:?}");
    let (window, forest) = (zones[0], zones[1]);
    assert_eq!(
        (window.gravity, window.radius),
        (Some(ZoneGravity::Outward), 30)
    );
    assert_eq!((window.bottom, window.top), (-620, -392));
    assert_eq!(
        (forest.gravity, forest.centre),
        (Some(ZoneGravity::Pull(Gravity::Up)), centre.xz())
    );
    // the forest's look and reach, the hall's over la Fenêtre, and the caves'
    assert!(zones[2].reach && zones[2].look.is_some());
    assert!(zones[3].reach && zones[3].look.is_some() && zones[3].centre == window.centre);
    assert!(zones[4].look.is_some() && !zones[4].reach);
    // the crystals round the window's rim, on its side and under la Dalle
    let generator = generator(&paths, SEED);
    let mut chunks = Chunks::new(&generator);
    let w = window.centre;
    let mut pulls = HashMap::<Gravity, usize>::new();
    for x in w.x - 36..=w.x + 36 {
        for z in w.y - 36..=w.y + 36 {
            for y in -412..=-392 {
                let cell = IVec3::new(x, y, z);
                let Some(crystal) = chunks.data(cell).and_then(|b| Crystal::of_block(cell, &b))
                else {
                    continue;
                };
                assert!(crystal.lit, "{cell}: its field on");
                let holder = chunks.block(cell + crystal.pull.pull());
                assert!(
                    holder.is_some(),
                    "{cell}: pulls {:?} toward nothing",
                    crystal.pull
                );
                *pulls.entry(crystal.pull).or_default() += 1;
            }
        }
    }
    // six to each of the four bays: four on its side pulling out, two under la Dalle pulling up
    assert_eq!(pulls.get(&Gravity::Up), Some(&8), "{pulls:?}");
    for side in [Gravity::East, Gravity::West, Gravity::North, Gravity::South] {
        assert_eq!(pulls.get(&side), Some(&4), "{pulls:?}");
    }
}

/// The bench's world of the Abyss (`server::bench`, `world:abyss`): its player joins in
/// Creative at the rim of the shaft, on its ground, and is turned to the shaft once it plays.
#[test]
fn the_bench_world_of_the_abyss_spawns_its_player_in_creative_at_the_rim() {
    let (_tmp, paths, centre) = abyss();
    let socket =
        server::acquire_local_ephemeral_udp_socket(std::net::Ipv4Addr::LOCALHOST.into()).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = shared::GameServerConfig {
        world_name: "ignored".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: shared::NewWorldSettings {
            seed: Some(SEED),
            ..Default::default()
        },
        auth: Default::default(),
        content: shared::ContentSource::Initial,
        mods: shared::ModSource::Off,
    };
    let server_paths = paths.clone();
    let server = std::thread::spawn(move || {
        server::bench::run(socket, config, server_paths, "world:abyss").unwrap()
    });
    let mut client = TestClient::join(addr, "delver");
    let (spawn, wells) = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => Some((
            answer
                .players
                .iter()
                .find(|p| p.name == "delver")?
                .data
                .position,
            answer.sky_wells.clone(),
        )),
        _ => None,
    });
    client.send(ClientToServerMessage::PlayerInputs(vec![
        PlayerFrameInput {
            time_ms: 1,
            delta_ms: 50,
            ..Default::default()
        },
    ]));
    let (yaw, pitch) = client.wait_for("the look to the shaft", |m| match m {
        ServerToClientMessage::ModLook { yaw, pitch } => Some((*yaw, *pitch)),
        _ => None,
    });
    let game_mode = client.wait_for_player("the player's state", |update| Some(update.game_mode));
    client.exit(server);
    assert_eq!(game_mode, GameMode::Creative);
    let feet = (spawn - Vec3::Y * 1.0).floor().as_ivec3();
    // out of the well, a few blocks past its edge toward the centre
    assert_eq!(well_surface(&wells, feet.x, feet.z), None, "{spawn}");
    let towards = (centre.xz() - feet.xz()).as_vec2().normalize();
    let edge = (1..40).find(|&step| {
        let at = feet.xz().as_vec2() + towards * step as f32;
        well_surface(&wells, at.x as i32, at.y as i32).is_some()
    });
    assert!(edge.is_some(), "no well within 40 blocks of {spawn}");
    // standing on the ground
    let ground = block_at(&generator(&paths, SEED), feet);
    assert!(
        ground.is_some_and(|block| !matches!(block.get_hitbox(), BlockHitbox::None)),
        "{ground:?} under {spawn}"
    );
    let above = block_at(&generator(&paths, SEED), feet + IVec3::Y);
    assert!(
        above.is_none_or(|block| matches!(block.get_hitbox(), BlockHitbox::None)),
        "{above:?} over the ground at {spawn}"
    );
    // looking at the centre, a little down
    let ahead = Vec2::new(-yaw.sin(), -yaw.cos());
    assert!(ahead.dot(towards) > 0.99, "{yaw} {towards}");
    assert!(pitch > 0.0);
}

#[test]
fn a_player_at_the_bottom_of_the_shaft_is_not_taken_back_to_the_spawn() {
    let (_tmp, paths, centre) = abyss();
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
    let position = client.wait_for_player("the answer to the last input", |m| match m {
        u if u.last_ack_time == last => Some(u.movement.position),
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
    let (_tmp, paths, centre) = abyss();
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
    let position = client.wait_for_player("the answer to the last input", |m| match m {
        u if u.last_ack_time == last => Some(u.movement.position),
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

/// The leaning log smelts and burns as the game's logs, and its planks burn as theirs.
#[test]
fn the_leaning_wood_burns_and_smelts_as_the_game_s() {
    let content = pack_content();
    let item = |name: &str| content.item_named(name).expect(name);
    let crafting = &content.crafting;
    let smelts = |name: &str| {
        crafting
            .smelting
            .iter()
            .find(|(input, _)| *input == item(name))
            .map(|&(_, output)| output)
    };
    let burns = |name: &str| {
        crafting
            .fuels
            .iter()
            .find(|(fuel, _)| *fuel == item(name))
            .map(|&(_, ticks)| ticks)
    };
    assert_eq!(smelts("abyss_leaning_log"), Some(item("charcoal")));
    assert_eq!(smelts("abyss_leaning_log"), smelts("oak_log"));
    assert_eq!(burns("abyss_leaning_log"), burns("oak_log"));
    assert!(burns("oak_log").is_some());
    assert_eq!(burns("abyss_leaning_planks"), burns("oak_planks"));
    assert!(burns("oak_planks").is_some());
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
/// of the spec, and the wyverns now and then a gravity crystal of the base game; each has its
/// model, its three clips and its sounds.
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
    let crystal = content.item_named("gravity_crystal").expect("the crystal");
    #[rustfmt::skip]
    let kinds = [
        ("abyss_wyvern", 30, [2.4, 1.4, 2.4], 8.0, Some(strike(2, 2.5, 1.6)), Some((scale, 1, 2)), Some(0.05), "AbyssWyvern"),
        ("abyss_matriarch", 90, [3.2, 1.8, 3.2], 7.0, Some(strike(4, 3.5, 2.2)), Some((scale, 4, 6)), Some(0.5), "AbyssMatriarch"),
        ("abyss_swift", 2, [0.5, 0.3, 0.5], 10.0, None, None, None, "AbyssSwift"),
        ("abyss_parasol", 4, [1.2, 1.2, 1.2], 1.2, None, Some((silk, 1, 2)), None, "AbyssParasol"),
    ];
    for (name, health, size, speed, strike, drop, crystals, model) in kinds {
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
            .chain(crystals.map(|p| (crystal, LootCount::Chance(p))))
            // The Old One also sheds the Veil Wings (the mobility overhaul, lot 6)
            .chain(
                (name == "abyss_matriarch")
                    .then_some((shared::world::ItemId::VeilWings, LootCount::Chance(0.35))),
            )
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

/// The Abyss's mod in a world of empty chunks (`pack_and_world`, on the ground of seed 0),
/// loaded 240 around the centre of its shaft from y -80 to 96 (a mob thinks when the chunk
/// under its own is loaded): its game folder, its mods, the world and the centre at y 0.
fn abyss_world() -> (
    tempfile::TempDir,
    shared::GameFolderPaths,
    Mods,
    ServerWorldMap,
    IVec3,
) {
    let (tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let (mut mods, mut world_map) = pack_and_world(&paths, IVec3::ZERO, IVec3::ZERO);
    let centre = mods
        .locate("abyss", IVec3::ZERO, &mut world_map)
        .flatten()
        .expect("the shaft")
        .with_y(0);
    world_map.chunks = ChunkMap::with_loaded_region(
        centre + IVec3::new(-240, -80, -240),
        centre + IVec3::new(240, 96, 240),
    );
    (tmp, paths, mods, world_map, centre)
}

/// Puts the player `id`, in survival, at `at` in `world_map`.
fn put_in(world_map: &mut ServerWorldMap, id: u64, at: Vec3) {
    let mut player = Player::new(id, format!("delver{id}"), at, Transform::default());
    player.game_mode = GameMode::Survival;
    world_map.players.insert(id, player);
}

/// Runs the server's ticks `ticks` for the mods, as the server does: the clock set, `tick` and
/// `think` called, the tick's budget closed.
fn run(mods: &mut Mods, world_map: &mut ServerWorldMap, ticks: std::ops::Range<u64>) {
    for now in ticks {
        mods.set_now(now);
        mods.tick(now, world_map);
        mods.think(now, world_map);
        mods.end_tick();
    }
}

/// The mobs of `world_map` named `name`: their positions (the centres of their bodies) and
/// what they were told.
fn creatures(world_map: &ServerWorldMap, name: &str) -> Vec<(Vec3, MobIntent)> {
    let kind = content().mob_named(name).expect("the kind");
    world_map
        .mobs
        .values()
        .filter(|mob| mob.kind == kind)
        .map(|mob| (mob.position, mob.intent))
        .collect()
}

/// The first tick of the night of day 1, and of the day after it.
const NIGHT: u64 = 24_000;
const DAY: u64 = NIGHT + 12_000;

/// No swift appears for a player in the middle of the shaft, far from the wall; for players
/// near the wall, every colony fills up to the same number of swifts, 3 blocks out of the wall
/// at y 10 to 60, a few at a time, and no more come (the pack's numbers, its colonies and its
/// swifts in each, are its own tests'). By day each is told to fly its loop, within 60 of
/// where it appeared.
#[test]
fn swifts_appear_at_a_colony_near_a_player() {
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_world();
    let middle = centre.as_vec3() + Vec3::new(0.5, 35.0, 0.5);
    put_in(&mut world_map, 1, middle);
    run(&mut mods, &mut world_map, DAY..DAY + 200);
    assert_eq!(creatures(&world_map, "abyss_swift"), []);

    // twelve players around the shaft, 150 out: every colony has one within 96
    for k in 0..12 {
        let angle = k as f32 * std::f32::consts::TAU / 12.0;
        let at = middle + 150.0 * Vec3::new(angle.cos(), 0.0, angle.sin());
        put_in(&mut world_map, 2 + k, at);
    }
    run(&mut mods, &mut world_map, DAY + 200..DAY + 220);
    let first = creatures(&world_map, "abyss_swift").len();
    run(&mut mods, &mut world_map, DAY + 220..DAY + 900);
    let swifts = creatures(&world_map, "abyss_swift");
    assert!(
        first >= 1 && first < swifts.len(),
        "{first}, then {}",
        swifts.len()
    );
    // the swifts of a colony appeared on one column, one over the other
    let mut colonies: HashMap<IVec2, Vec<Vec3>> = HashMap::new();
    for &(at, intent) in &swifts {
        colonies
            .entry(at.xz().floor().as_ivec2())
            .or_default()
            .push(at);
        let out = (at.xz() - middle.xz()).length();
        assert!((150.0..240.0).contains(&out), "{at} is {out} out");
        assert!((10.0..62.0).contains(&at.y), "{at}");
        let MobIntent::FlyTo(to) = intent else {
            panic!("{at}: {intent:?}");
        };
        assert!(to.distance(at) <= 60.0, "{at} told to {to}");
    }
    assert!(colonies.len() > 1, "{:?}", colonies.keys());
    let full = colonies.values().next().unwrap().len();
    assert!(
        colonies.values().all(|swifts| swifts.len() == full),
        "colonies not all full: {:?}",
        colonies.values().map(Vec::len).collect::<Vec<_>>()
    );
    run(&mut mods, &mut world_map, DAY + 900..DAY + 1100);
    assert_eq!(creatures(&world_map, "abyss_swift").len(), swifts.len());
    assert!(mods.take_notices().is_empty());
}

/// At night, around a player in the shaft over the Veil, parasols appear on the Veil's top, one
/// at a time up to a cap, and are told to rise. By day, they are told to sink straight down, and
/// are gone before the day ends. The Veil's top is read from the pack's sky well and the body
/// from the content, the pack's numbers (its cap, its ring, its time out by day) are left to its
/// own tests (`common/src/life/parasols.rs`): the bug this catches is one of the engine and the
/// mod together, parasols that never come, stay by day, or float off the Veil.
#[test]
fn parasols_rise_at_night_around_a_player_in_the_shaft_and_go_by_day() {
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_world();
    let player = centre.as_vec3() + Vec3::new(40.5, veil_top() + 20.0, 0.5);
    put_in(&mut world_map, 1, player);
    let parasol = content().mob_named("abyss_parasol").expect("the kind");
    let half_body = content().mob(parasol).size[1] / 2.0;
    // none by day
    run(&mut mods, &mut world_map, DAY..DAY + 100);
    assert_eq!(creatures(&world_map, "abyss_parasol"), []);
    // at night, they come one at a time, then no more
    run(&mut mods, &mut world_map, NIGHT..NIGHT + 20);
    let first = creatures(&world_map, "abyss_parasol").len();
    run(&mut mods, &mut world_map, NIGHT + 20..NIGHT + 1000);
    let parasols = creatures(&world_map, "abyss_parasol");
    assert!(
        first >= 1 && first < parasols.len(),
        "{first}, then {}",
        parasols.len()
    );
    run(&mut mods, &mut world_map, NIGHT + 1000..NIGHT + 1100);
    assert_eq!(
        creatures(&world_map, "abyss_parasol").len(),
        parasols.len(),
        "no cap"
    );
    for &(at, intent) in &parasols {
        // the centre of a body whose feet are on the Veil's top
        assert_eq!(at.y, veil_top() + 1.0 + half_body, "{at}");
        let aside = (at.xz() - player.xz()).length();
        assert!(aside > 1.0, "{at} on the player");
        let MobIntent::FlyTo(to) = intent else {
            panic!("{at}: {intent:?}");
        };
        assert!(to.y > at.y, "{at} told to {to}");
    }
    run(&mut mods, &mut world_map, DAY..DAY + 20);
    let sinking = creatures(&world_map, "abyss_parasol");
    assert_eq!(sinking.len(), parasols.len(), "gone at once at dawn");
    for (at, intent) in sinking {
        let MobIntent::FlyTo(to) = intent else {
            panic!("{at}: {intent:?}");
        };
        assert!(to.y < at.y && to.xz() == at.xz(), "{at} told to {to}");
    }
    // gone before the day ends, a second at a time
    let mut now = DAY + 20;
    while !creatures(&world_map, "abyss_parasol").is_empty() {
        assert!(now < NIGHT + 24_000, "parasols still out at dusk");
        run(&mut mods, &mut world_map, now..now + 20);
        now += 20;
    }
    assert!(mods.take_notices().is_empty());
}

/// What the creatures remember is kept with the mod's state: the parasols told to sink at dawn
/// are gone 60 s after it, though the mod was reloaded in between.
#[test]
fn the_creatures_are_remembered_across_a_reload() {
    let (_tmp, paths, mut mods, mut world_map, centre) = abyss_world();
    let player = centre.as_vec3() + Vec3::new(40.5, -10.0, 0.5);
    put_in(&mut world_map, 1, player);
    run(&mut mods, &mut world_map, NIGHT..NIGHT + 100);
    assert_eq!(creatures(&world_map, "abyss_parasol").len(), 5);
    run(&mut mods, &mut world_map, DAY..DAY + 1000);
    assert_eq!(creatures(&world_map, "abyss_parasol").len(), 5);

    reload_gameplay(&paths);
    mods.reload_all(&mut world_map);
    let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(told, ["Mod abyss reloaded"]);
    run(&mut mods, &mut world_map, DAY + 1000..DAY + 1196);
    assert_eq!(creatures(&world_map, "abyss_parasol").len(), 5);
    // a parasol forgotten would count its 60 s from the reload
    run(&mut mods, &mut world_map, DAY + 1196..DAY + 1204);
    assert_eq!(creatures(&world_map, "abyss_parasol"), []);
    assert!(mods.take_notices().is_empty());
}

/// `abyss_world`, loaded up to y 176: over le Doigt's top, its nest and la Vieille's flight.
fn abyss_sky_world() -> (
    tempfile::TempDir,
    shared::GameFolderPaths,
    Mods,
    ServerWorldMap,
    IVec3,
) {
    let (tmp, paths, mods, mut world_map, centre) = abyss_world();
    world_map.chunks = ChunkMap::with_loaded_region(
        centre + IVec3::new(-240, -80, -240),
        centre + IVec3::new(240, 176, 240),
    );
    (tmp, paths, mods, world_map, centre)
}

/// Puts the player `id` at `at`, in creative: no wyvern dives at it.
fn put_creative(world_map: &mut ServerWorldMap, id: u64, at: Vec3) {
    put_in(world_map, id, at);
    world_map.players.get_mut(&id).unwrap().game_mode = GameMode::Creative;
}

/// The top of le Doigt, the pack's `common::DOIGT_TOP`, and the height of the centre of la
/// Vieille's body and of a wyvern's over the floor of their nest when they appear: 2 for their
/// feet, half of their 1.8 and 1.4.
const DOIGT_TOP: f32 = 104.0;
const MATRIARCH_OVER: f32 = 2.0 + 0.9;
const WYVERN_OVER: f32 = 2.0 + 0.7;

/// The cell of the floor of the nest a creature appeared over, at `at`, `over` it.
fn nest_floor(at: Vec3, over: f32) -> IVec3 {
    IVec3::new(
        at.x.floor() as i32,
        (at.y - over).round() as i32,
        at.z.floor() as i32,
    )
}

/// A player over the centre of the shaft, 110 up, by day: la Vieille appears over her nest on
/// le Doigt with its wyvern, and the other nests' wyverns over theirs, two a nest at most, all
/// in the first second; la Vieille is told to soar 100 to 140 up.
#[test]
fn a_player_near_le_doigt_meets_la_vieille_and_a_wyvern() {
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_sky_world();
    put_creative(
        &mut world_map,
        1,
        centre.as_vec3() + Vec3::new(0.5, 110.0, 0.5),
    );
    run(&mut mods, &mut world_map, DAY..DAY + 21);
    let matriarchs = creatures(&world_map, "abyss_matriarch");
    let [(old, intent)] = matriarchs[..] else {
        panic!("{matriarchs:?}");
    };
    assert!(old.y > DOIGT_TOP, "{old}");
    let MobIntent::FlyTo(to) = intent else {
        panic!("{intent:?}");
    };
    assert!((100.0..=140.0).contains(&to.y), "told to {to}");
    let wyverns = creatures(&world_map, "abyss_wyvern");
    // le Doigt's wyvern appeared with her, over the same floor (its body 1.4 high)
    let floor = nest_floor(old, MATRIARCH_OVER);
    let beside = |at: Vec3| nest_floor(at, WYVERN_OVER) == floor;
    assert_eq!(wyverns.iter().filter(|(at, _)| beside(*at)).count(), 1);
    let mut nests: HashMap<IVec3, usize> = HashMap::new();
    for (at, _) in &wyverns {
        *nests.entry(nest_floor(*at, WYVERN_OVER)).or_default() += 1;
    }
    assert!(nests.len() >= 2, "{nests:?}");
    assert!(nests.values().all(|&n| n <= 2), "{nests:?}");
    run(&mut mods, &mut world_map, DAY + 21..DAY + 400);
    assert_eq!(creatures(&world_map, "abyss_wyvern").len(), wyverns.len());
    assert_eq!(creatures(&world_map, "abyss_matriarch").len(), 1);
    assert!(mods.take_notices().is_empty());
}

/// A nest whose wyverns could not appear, their chunk not loaded yet (a player who just came),
/// calls for them again once it is, the same day: la Vieille comes as soon as the sky over le
/// Doigt is loaded.
#[test]
fn a_nest_calls_again_for_the_wyverns_that_could_not_appear() {
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_world();
    // loaded up to y 80: le Doigt's nest, over its top at 104, is not
    world_map.chunks = ChunkMap::with_loaded_region(
        centre + IVec3::new(-240, -80, -240),
        centre + IVec3::new(240, 80, 240),
    );
    put_creative(
        &mut world_map,
        1,
        centre.as_vec3() + Vec3::new(0.5, 90.0, 0.5),
    );
    run(&mut mods, &mut world_map, DAY..DAY + 41);
    assert_eq!(creatures(&world_map, "abyss_matriarch"), []);
    world_map.chunks = ChunkMap::with_loaded_region(
        centre + IVec3::new(-240, -80, -240),
        centre + IVec3::new(240, 176, 240),
    );
    run(&mut mods, &mut world_map, DAY + 41..DAY + 62);
    assert_eq!(creatures(&world_map, "abyss_matriarch").len(), 1);
    assert!(mods.take_notices().is_empty());
}

/// A wyvern gone is replaced at the next dawn, not before: not after a reload of the mod either,
/// which keeps the day each nest last called for its wyverns.
#[test]
fn no_more_wyverns_than_the_nests_ask_after_a_reload() {
    let (_tmp, paths, mut mods, mut world_map, centre) = abyss_sky_world();
    put_creative(
        &mut world_map,
        1,
        centre.as_vec3() + Vec3::new(0.5, 110.0, 0.5),
    );
    run(&mut mods, &mut world_map, DAY..DAY + 200);
    let wyverns = creatures(&world_map, "abyss_wyvern").len();
    assert!(wyverns >= 3, "{wyverns}");
    let kind = content().mob_named("abyss_wyvern").unwrap();
    let gone = *world_map
        .mobs
        .iter()
        .find(|(_, mob)| mob.kind == kind)
        .unwrap()
        .0;
    world_map.mobs.remove(&gone);
    run(&mut mods, &mut world_map, DAY + 200..DAY + 400);
    assert_eq!(creatures(&world_map, "abyss_wyvern").len(), wyverns - 1);

    reload_gameplay(&paths);
    mods.reload_all(&mut world_map);
    let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(told, ["Mod abyss reloaded"]);
    run(&mut mods, &mut world_map, DAY + 400..DAY + 600);
    assert_eq!(creatures(&world_map, "abyss_wyvern").len(), wyverns - 1);
    assert_eq!(creatures(&world_map, "abyss_matriarch").len(), 1);
    // the next dawn
    let dawn = DAY + 24_000;
    run(&mut mods, &mut world_map, dawn..dawn + 200);
    assert_eq!(creatures(&world_map, "abyss_wyvern").len(), wyverns);
    assert_eq!(creatures(&world_map, "abyss_matriarch").len(), 1);
    assert!(mods.take_notices().is_empty());
}

/// At night, a player who breaks an egg of la Vieille's nest is attacked by her and by her
/// nest's wyvern; the player beside it, in survival too, is not.
#[test]
fn breaking_an_egg_sends_la_vieille_at_the_breaker() {
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_sky_world();
    let over = centre.as_vec3() + Vec3::new(0.5, 110.0, 0.5);
    put_in(&mut world_map, 1, over);
    put_in(&mut world_map, 2, over + Vec3::X * 3.0);
    run(&mut mods, &mut world_map, NIGHT..NIGHT + 21);
    let [(old, intent)] = creatures(&world_map, "abyss_matriarch")[..] else {
        panic!("la Vieille");
    };
    assert!(!matches!(intent, MobIntent::Attack(_)), "{intent:?}");
    let floor = nest_floor(old, MATRIARCH_OVER);

    mods.events(&mut world_map);
    world_map.mod_events.push(ModEvent::BlockBroken {
        player: 1,
        pos: floor,
        block: named("abyss_wyvern_egg"),
    });
    mods.events(&mut world_map);
    run(&mut mods, &mut world_map, NIGHT + 21..NIGHT + 40);
    let [(_, intent)] = creatures(&world_map, "abyss_matriarch")[..] else {
        panic!("la Vieille");
    };
    assert_eq!(intent, MobIntent::Attack(1));
    let wyverns = creatures(&world_map, "abyss_wyvern");
    let beside = |at: Vec3| nest_floor(at, WYVERN_OVER) == floor;
    let mine: Vec<_> = wyverns.iter().filter(|(at, _)| beside(*at)).collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].1, MobIntent::Attack(1));
    assert!(wyverns.iter().all(|(_, i)| *i != MobIntent::Attack(2)));
    assert!(mods.take_notices().is_empty());
}

/// A wyvern is tamed by the third lantern fruit a player feeds it, its hand empty of fruit
/// a right click does nothing; tamed, it is the player's, hovers where it was left, seats its
/// owner at the reins and another player behind.
#[test]
fn a_wyvern_fed_three_lantern_fruits_is_tamed_and_ridden() {
    use shared::world::{ItemStack, ServerMob};
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_world();
    let at = centre.as_vec3() + Vec3::new(0.5, 40.0, 0.5);
    put_creative(&mut world_map, 1, at);
    put_creative(&mut world_map, 2, at + Vec3::X * 3.0);
    let fruit = content()
        .item_named("abyss_lantern_fruit")
        .expect("the fruit");
    let stack = ItemStack {
        item_id: fruit,
        item_type: fruit.get_default_type(),
        nb: 4,
    };
    let feeder = world_map.players.get_mut(&1).unwrap();
    assert_eq!(feeder.inventory.add_item_to_inventory(stack), 0);
    let kind = content().mob_named("abyss_wyvern").unwrap();
    assert!(content().mob(kind).mount);
    let wyvern = 9_000;
    world_map
        .mobs
        .insert(wyvern, ServerMob::new(kind, at + Vec3::Z * 3.0));
    let fruits = |world_map: &ServerWorldMap| {
        let inventory = &world_map.players[&1].inventory;
        inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == fruit)
            .map(|stack| stack.nb)
            .sum::<u32>()
    };
    let owner = |world_map: &ServerWorldMap| world_map.mobs[&wyvern].owner.clone();

    // no fruit in hand: nothing
    mods.use_mob(2, wyvern, &mut world_map);
    assert_eq!(owner(&world_map), None);
    assert!(world_map.players[&2].riding.is_none());
    for fed in 1..=2 {
        mods.use_mob(1, wyvern, &mut world_map);
        assert_eq!(fruits(&world_map), 4 - fed);
        assert_eq!(owner(&world_map), None, "{fed} fruits");
    }
    mods.use_mob(1, wyvern, &mut world_map);
    assert_eq!(fruits(&world_map), 1);
    assert_eq!(owner(&world_map).as_deref(), Some("delver1"));

    run(&mut mods, &mut world_map, DAY..DAY + 5);
    assert_eq!(world_map.mobs[&wyvern].intent, MobIntent::Stand);

    mods.use_mob(1, wyvern, &mut world_map);
    let riding = world_map.players[&1].riding.expect("the owner rides");
    assert_eq!((riding.mob, riding.seat), (wyvern, 0));
    assert!(riding.flier);
    mods.use_mob(2, wyvern, &mut world_map);
    let riding = world_map.players[&2].riding.expect("the passenger rides");
    assert_eq!((riding.mob, riding.seat), (wyvern, 1));
    assert_eq!(fruits(&world_map), 1, "a tamed wyvern eats no more");
    assert!(mods.take_notices().is_empty());
}

#[test]
fn creatures_hatched_from_spawn_eggs_live_where_they_were_put() {
    use shared::world::ServerMob;
    let (_tmp, _paths, mut mods, mut world_map, centre) = abyss_world();
    // over the middle of the shaft, far from the nests, the wall's colonies and the Veil
    let point = centre.as_vec3() + Vec3::new(0.5, 40.0, 0.5);
    put_creative(&mut world_map, 1, point);
    let names = [
        "abyss_wyvern",
        "abyss_matriarch",
        "abyss_swift",
        "abyss_parasol",
    ];
    for (n, name) in names.into_iter().enumerate() {
        let kind = content().mob_named(name).unwrap();
        let hatched = ServerMob {
            hatched: Some(point),
            ..ServerMob::new(kind, point + Vec3::Y * 2.0)
        };
        world_map.mobs.insert(9_000 + n as u128, hatched);
    }
    let horizontally = |at: Vec3| (at - point).with_y(0.0).length();
    for now in (DAY..DAY + 600).chain(NIGHT + 24_000..NIGHT + 24_600) {
        run(&mut mods, &mut world_map, now..now + 1);
        for (n, name) in names.into_iter().enumerate() {
            let mob = world_map.mobs.get(&(9_000 + n as u128));
            let mob = mob.unwrap_or_else(|| panic!("{name} hatched stays, at {now}"));
            if let MobIntent::FlyTo(to) = mob.intent {
                assert!(horizontally(to) <= 30.0, "{name} flies to {to} at {now}");
            }
        }
    }
    // no part of the pack's populations: the shaft still calls its own wyverns
    let wyvern = content().mob_named("abyss_wyvern").unwrap();
    let wild = world_map
        .mobs
        .values()
        .filter(|mob| mob.kind == wyvern && mob.hatched.is_none())
        .count();
    assert!(wild > 0, "the nests call their wyverns");
    assert!(mods.take_notices().is_empty());
}

/// The creatures under the Veil, with the healths, boxes, speeds, strikes and drops of the
/// spec, each its model, its three clips and its sounds: the tortoise, the weaver and the
/// prowler walk, the snatcher flies. The web is passed through and climbed, cushions a fall,
/// is aimed at as a whole cell and gives a silk; three silks make two ropes as fibre does, and
/// the tortoise's egg is a food. Two claws and leather make the climbing claws, a passive
/// accessory that climbs as the ice axes do; the snatcher's jelly cushions a fall. The Veil
/// Serpent flies, peaceful, and drops 3 to 5 scales.
#[test]
fn the_pack_defines_its_creatures_under_the_veil() {
    use shared::content::BlockFlags;
    use shared::world::{hostiles::Strike, Ingredient, LootCount};
    let content = pack_content();
    let item = |name: &str| content.item_named(name).expect(name);
    let strike = Strike {
        damage: 4,
        reach: 2.2,
        cooldown: 30,
        knock_back: 2.0,
    };
    let shove = Strike {
        damage: 3,
        reach: 1.6,
        cooldown: 30,
        knock_back: 9.0,
    };
    #[rustfmt::skip]
    let kinds = [
        ("abyss_tortoise", 80, [2.6, 2.2, 2.6], 0.8, None, (item("abyss_glowcap"), 2, 4), "AbyssTortoise"),
        ("abyss_weaver", 30, [1.4, 1.0, 1.4], 2.0, Some(strike), (item("abyss_weaver_silk"), 2, 4), "AbyssWeaver"),
        ("abyss_prowler", 24, [1.2, 1.1, 1.2], 4.5, Some(shove), (item("abyss_prowler_claw"), 1, 2), "AbyssProwler"),
        ("abyss_snatcher", 20, [1.6, 1.6, 1.6], 7.0, None, (item("abyss_veil_jelly"), 1, 2), "AbyssSnatcher"),
        ("abyss_serpent", 200, [3.0, 2.0, 3.0], 6.0, None, (item("abyss_serpent_scale"), 3, 5), "AbyssSerpent"),
    ];
    for (name, health, size, speed, strike, (drop, min, max), model) in kinds {
        let props = content.mob(content.mob_named(name).expect(name));
        let flies = matches!(name, "abyss_snatcher" | "abyss_serpent");
        assert_eq!(props.flies, flies, "{name}");
        assert_eq!(props.health, health, "{name}");
        assert_eq!(props.size, size, "{name}");
        assert_eq!(props.walk_speed, speed, "{name}");
        assert_eq!(props.strike, strike, "{name}");
        let drops: Vec<_> = props.drops.iter().map(|l| (l.item, l.count)).collect();
        assert_eq!(drops, [(drop, LootCount::Range(min, max))], "{name}");
        assert_eq!(props.model, format!("models/animated/{model}.glb"));
        assert_eq!(props.sounds, name);
        let data = source_content().parent().expect("data").to_path_buf();
        assert!(data.join(&props.model).is_file(), "{name}'s model");
        for sound in ["cry1", "cry2", "hurt"] {
            let path = data.join(format!("sounds/mob/{name}/{sound}.ogg"));
            assert!(path.is_file(), "{}", path.display());
        }
    }
    let web = content.block(content.block_named("abyss_web").expect("the web"));
    assert!(web.flags.contains(BlockFlags::CUSHION) && web.flags.contains(BlockFlags::CLIMB));
    assert_eq!(web.hitbox, shared::world::BlockHitbox::None);
    assert_eq!(web.ray_hitbox, shared::world::BlockHitbox::FullBlock);
    let jelly = content.block(content.block_named("abyss_veil_jelly").expect("the jelly"));
    assert!(jelly.flags.contains(BlockFlags::CUSHION));
    let claws = item("abyss_climbing_claws");
    let accessory = content
        .item(claws)
        .accessory
        .as_ref()
        .expect("an accessory");
    assert_eq!(
        accessory.grants,
        [shared::players::accessories::AccessoryMove::Climb]
    );
    let made = content
        .crafting
        .recipes
        .iter()
        .find(|r| r.output == claws)
        .expect("the claws' recipe");
    let used: Vec<_> = made.cells.iter().flatten().collect();
    let (claw, leather) = (item("abyss_prowler_claw"), item("leather"));
    assert_eq!(used.len(), 3, "{used:?}");
    assert_eq!(
        used.iter()
            .filter(|i| ***i == Ingredient::Item(claw))
            .count(),
        2
    );
    assert!(used.contains(&&Ingredient::Item(leather)));
    let rope = content
        .crafting
        .recipes
        .iter()
        .find(|r| {
            r.output == item("rope")
                && r.cells
                    .contains(&Some(Ingredient::Item(item("abyss_weaver_silk"))))
        })
        .expect("silk makes rope");
    assert_eq!(rope.nb, 2);
    assert!(item("abyss_tortoise_egg").food_value().is_some());
}

/// `abyss_world`, loaded under the Veil only, 120 around a point 60 out of the centre at y -200,
/// over a floor of `floor` there: its game folder, its mods, the world and that point.
fn deep_world(
    floor: &str,
) -> (
    tempfile::TempDir,
    shared::GameFolderPaths,
    Mods,
    ServerWorldMap,
    IVec3,
) {
    let (tmp, paths, mods, mut world_map, centre) = abyss_world();
    let at = centre + IVec3::new(60, -200, 0);
    world_map.chunks =
        ChunkMap::with_loaded_region(at - IVec3::new(120, 30, 120), at + IVec3::new(120, 30, 120));
    let wide = IVec3::new(70, 0, 70);
    world_map
        .chunks
        .fill_box(at - wide, at + wide, named(floor));
    (tmp, paths, mods, world_map, at)
}

/// The mobs of `world_map` named `name`, by id.
fn creature_ids(world_map: &ServerWorldMap, name: &str) -> Vec<u128> {
    let kind = content().mob_named(name).expect("the kind");
    let mut ids: Vec<u128> = world_map
        .mobs
        .iter()
        .filter(|(_, mob)| mob.kind == kind)
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    ids
}

/// How many of `item` the player `id` carries.
fn carried(world_map: &ServerWorldMap, id: u64, item: &str) -> u32 {
    let item = content().item_named(item).expect(item);
    world_map.players[&id]
        .inventory
        .inner
        .values()
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

/// The cells of `block` within `reach` of `at`.
fn cells_of(world_map: &ServerWorldMap, at: IVec3, reach: i32, block: &str) -> Vec<IVec3> {
    let block = named(block);
    let mut cells = Vec::new();
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                let cell = at + IVec3::new(x, y, z);
                if world_map
                    .chunks
                    .get_block(cell)
                    .is_some_and(|b| b.id == block)
                {
                    cells.push(cell);
                }
            }
        }
    }
    cells
}

/// Under the Veil, on wide grass, two garden tortoises appear around a player, 24 to 56 from
/// it, on the grass, and no more come; they graze round where they appeared. A right click
/// harvests a garden: glowcaps and deep blossom, once a day, then nothing until the next. In a
/// day each lays one egg on the grass beside it.
#[test]
fn garden_tortoises_graze_give_their_garden_once_a_day_and_lay() {
    let (_tmp, paths, mut mods, mut world_map, floor) = deep_world("grass");
    let player = floor.as_vec3() + Vec3::new(0.5, 1.9, 0.5);
    put_in(&mut world_map, 1, player);
    run(&mut mods, &mut world_map, DAY..DAY + 200);
    let tortoises = creatures(&world_map, "abyss_tortoise");
    assert_eq!(tortoises.len(), 2, "{tortoises:?}");
    for &(at, intent) in &tortoises {
        // the centre of a body 2.2 high whose feet are on the grass
        assert_eq!(at.y, floor.y as f32 + 1.0 + 1.1, "{at}");
        let aside = (at.xz() - player.xz()).length();
        assert!((23.0..=57.0).contains(&aside), "{at} is {aside} aside");
        match intent {
            MobIntent::Stand => {}
            // a point within 12 of where it appeared, as it is
            MobIntent::WalkTo(to) => assert!(to.distance(at) <= 24.5, "{at} told to {to}"),
            other => panic!("{at}: {other:?}"),
        }
    }
    run(&mut mods, &mut world_map, DAY + 200..DAY + 600);
    assert_eq!(creatures(&world_map, "abyss_tortoise").len(), 2);

    let tortoise = creature_ids(&world_map, "abyss_tortoise")[0];
    mods.use_mob(1, tortoise, &mut world_map);
    let (glowcaps, blossoms) = (
        carried(&world_map, 1, "abyss_glowcap"),
        carried(&world_map, 1, "abyss_blossom"),
    );
    assert!((1..=2).contains(&glowcaps) && (1..=2).contains(&blossoms));
    // nothing ripe: nothing more the same day, though the mod was reloaded in between
    mods.use_mob(1, tortoise, &mut world_map);
    assert_eq!(carried(&world_map, 1, "abyss_glowcap"), glowcaps);
    reload_gameplay(&paths);
    mods.reload_all(&mut world_map);
    let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(told, ["Mod abyss reloaded"]);
    mods.use_mob(1, tortoise, &mut world_map);
    assert_eq!(carried(&world_map, 1, "abyss_glowcap"), glowcaps);
    // each laid one egg by the end of the world day (its first half is the night, `NIGHT`)
    let next_day = NIGHT + 24_000;
    run(&mut mods, &mut world_map, DAY + 600..next_day);
    let eggs = cells_of(&world_map, floor + IVec3::Y, 60, "abyss_tortoise_egg");
    assert_eq!(eggs.len(), 2, "{eggs:?}");
    assert!(eggs.iter().all(|egg| egg.y == floor.y + 1));
    // the day after, ripe again
    run(&mut mods, &mut world_map, next_day..next_day + 20);
    mods.use_mob(1, tortoise, &mut world_map);
    assert!(carried(&world_map, 1, "abyss_glowcap") > glowcaps);
    assert!(mods.take_notices().is_empty());
}

/// Whether `cells` are of a piece in their plane z (by faces and edges), and held by a block of
/// `world_map` beside one of them.
fn of_a_piece(world_map: &ServerWorldMap, cells: &[IVec3]) -> bool {
    let around = |c: IVec3| {
        (-1..=1)
            .flat_map(move |x| (-1..=1).map(move |y| c + IVec3::new(x, y, 0)))
            .filter(move |&n| n != c)
    };
    let Some(&start) = cells.first() else {
        return true;
    };
    let mut reached = vec![start];
    let mut k = 0;
    while k < reached.len() {
        for n in around(reached[k]) {
            if cells.contains(&n) && !reached.contains(&n) {
                reached.push(n);
            }
        }
        k += 1;
    }
    let solid = |c: IVec3| {
        let block = world_map.chunks.get_block(c).map(|b| b.id);
        block.is_some_and(|b| b != named("abyss_web"))
    };
    reached.len() == cells.len() && cells.iter().any(|&c| around(c).any(solid))
}

/// Under the Veil, on roots, one weaver appears around a player. In a frame of roots put round
/// it, it weaves its web: an orb across z, one cell a second, of a piece and held by the frame
/// after each, and never attacks the player beside it, until the player breaks a cell of its
/// web: then it attacks that player, for 30 s, and mends the cell once calm. Hurt, it attacks
/// the player nearest it.
#[test]
fn a_weaver_weaves_and_attacks_only_who_breaks_its_web_or_hurts_it() {
    let (_tmp, _paths, mut mods, mut world_map, floor) = deep_world("abyss_root");
    let player = floor.as_vec3() + Vec3::new(0.5, 1.9, 0.5);
    put_in(&mut world_map, 1, player);
    // the prowlers of the roots are another test's: none here
    let run = |mods: &mut Mods, world_map: &mut ServerWorldMap, ticks| {
        run(mods, world_map, ticks);
        let prowler = content().mob_named("abyss_prowler").expect("the kind");
        world_map.mobs.retain(|_, mob| mob.kind != prowler);
    };
    run(&mut mods, &mut world_map, DAY..DAY + 200);
    let weavers = creature_ids(&world_map, "abyss_weaver");
    let [weaver] = weavers[..] else {
        panic!("{weavers:?}");
    };
    let home = world_map.mobs[&weaver].position;
    // a frame of roots across z round it: two posts 8 aside, a bar 14 over the floor
    let (cell, root) = (home.floor().as_ivec3(), named("abyss_root"));
    let top = floor.y + 14;
    for x in [cell.x - 8, cell.x + 8] {
        let post = IVec3::new(x, floor.y, cell.z);
        world_map.chunks.fill_box(post, post.with_y(top), root);
    }
    let bar = IVec3::new(cell.x - 8, top, cell.z);
    world_map.chunks.fill_box(bar, bar.with_x(cell.x + 8), root);
    // a second player, in survival, beside it but out of the web's plane: never attacked
    put_in(&mut world_map, 2, home + Vec3::new(3.0, 0.4, 3.0));
    let mut now = DAY + 200;
    let mut woven = 0;
    for _ in 0..80 {
        run(&mut mods, &mut world_map, now..now + 100);
        now += 100;
        let (_, intent) = creatures(&world_map, "abyss_weaver")[0];
        assert!(!matches!(intent, MobIntent::Attack(_)), "{intent:?}");
        let webs = cells_of(&world_map, cell, 16, "abyss_web");
        // never more than a cell a second, never a cell on its own
        assert!(webs.len() <= woven + 5, "{} after {woven}", webs.len());
        assert!(of_a_piece(&world_map, &webs), "{webs:?}");
        woven = webs.len();
    }
    assert_eq!(creature_ids(&world_map, "abyss_weaver"), [weaver]);
    let webs = cells_of(&world_map, cell, 16, "abyss_web");
    assert!(webs.len() >= 60, "{}", webs.len());
    assert!(webs.iter().all(|c| c.z == cell.z), "{webs:?}");

    let broken = webs[webs.len() / 2];
    world_map.chunks.remove_block(broken);
    mods.events(&mut world_map);
    world_map.mod_events.push(ModEvent::BlockBroken {
        player: 2,
        pos: broken,
        block: named("abyss_web"),
    });
    mods.events(&mut world_map);
    run(&mut mods, &mut world_map, now..now + 8);
    let (_, intent) = creatures(&world_map, "abyss_weaver")[0];
    assert_eq!(intent, MobIntent::Attack(2));
    // no weaving while angry; calm after 30 s, and the cell mended
    run(&mut mods, &mut world_map, now + 8..now + 592);
    assert!(cells_of(&world_map, broken, 0, "abyss_web").is_empty());
    run(&mut mods, &mut world_map, now + 592..now + 680);
    let (at, intent) = creatures(&world_map, "abyss_weaver")[0];
    assert!(!matches!(intent, MobIntent::Attack(_)), "{intent:?}");
    assert_eq!(cells_of(&world_map, broken, 0, "abyss_web"), [broken]);
    // then a blow from no one in particular: the nearest prey is attacked
    world_map.players.get_mut(&2).unwrap().position = at + Vec3::new(30.0, 0.0, 0.0);
    world_map.players.get_mut(&1).unwrap().position = at + Vec3::new(4.0, 0.0, 0.0);
    world_map.mobs.get_mut(&weaver).unwrap().damage += 5;
    run(&mut mods, &mut world_map, now + 680..now + 688);
    let (_, intent) = creatures(&world_map, "abyss_weaver")[0];
    assert_eq!(intent, MobIntent::Attack(1));
    assert!(mods.take_notices().is_empty());
}

/// Under the Veil, on roots, one root prowler appears around a player, 24 to 48 from it, on a
/// root, and no more come. Six behind a player whose back is to it, it pounces (told to attack
/// it for 2 s), then backs off, away from it; faced within 10, it stops, and after a second
/// backs off 12 farther; hurt, it pounces at the nearest prey at once.
#[test]
fn a_root_prowler_pounces_at_a_back_turned_and_backs_off_when_faced() {
    let (_tmp, _paths, mut mods, mut world_map, floor) = deep_world("abyss_root");
    // its look toward -z, the default camera's
    let player = floor.as_vec3() + Vec3::new(0.5, 1.9, 0.5);
    put_in(&mut world_map, 1, player);
    run(&mut mods, &mut world_map, DAY..DAY + 200);
    let prowlers = creatures(&world_map, "abyss_prowler");
    let [(at, _)] = prowlers[..] else {
        panic!("{prowlers:?}");
    };
    // the centre of a body 1.1 high whose feet are on the roots
    assert_eq!(at.y, floor.y as f32 + 1.0 + 0.55, "{at}");
    let aside = (at.xz() - player.xz()).length();
    assert!((23.0..=49.0).contains(&aside), "{at} is {aside} aside");
    run(&mut mods, &mut world_map, DAY + 200..DAY + 600);
    let [prowler] = creature_ids(&world_map, "abyss_prowler")[..] else {
        panic!("one prowler");
    };
    let intent = |world_map: &ServerWorldMap| world_map.mobs[&prowler].intent;
    // six behind the player: it pounces, for 2 s
    let behind = Vec3::new(player.x, at.y, player.z + 6.0);
    world_map.mobs.get_mut(&prowler).unwrap().position = behind;
    let now = DAY + 600;
    run(&mut mods, &mut world_map, now..now + 8);
    assert_eq!(intent(&world_map), MobIntent::Attack(1));
    run(&mut mods, &mut world_map, now + 8..now + 36);
    assert_eq!(intent(&world_map), MobIntent::Attack(1));
    // then it backs off, 12 farther
    run(&mut mods, &mut world_map, now + 36..now + 44);
    let MobIntent::WalkTo(to) = intent(&world_map) else {
        panic!("{:?}", intent(&world_map));
    };
    assert!(to.z > behind.z + 10.0, "{to}");
    // the player turns to it: once it stalks again, it stops, then backs off 12 from where it
    // is
    world_map.players.get_mut(&1).unwrap().camera_transform =
        Transform::default().looking_to(Vec3::Z, Vec3::Y);
    run(&mut mods, &mut world_map, now + 44..now + 164);
    assert_eq!(intent(&world_map), MobIntent::Stand);
    run(&mut mods, &mut world_map, now + 164..now + 184);
    let MobIntent::WalkTo(to) = intent(&world_map) else {
        panic!("{:?}", intent(&world_map));
    };
    assert!((to.xz() - player.xz()).length() > 6.0 + 12.0 - 1.0, "{to}");
    // hurt: at the player, at once
    world_map.mobs.get_mut(&prowler).unwrap().damage += 5;
    run(&mut mods, &mut world_map, now + 184..now + 192);
    assert_eq!(intent(&world_map), MobIntent::Attack(1));
    assert!(mods.take_notices().is_empty());
}

/// `abyss_world`, loaded 120 around the centre from y -150 to 0: the Veil, and under it, all
/// air.
fn veil_world() -> (
    tempfile::TempDir,
    shared::GameFolderPaths,
    Mods,
    ServerWorldMap,
    IVec3,
) {
    let (tmp, paths, mods, mut world_map, centre) = abyss_world();
    world_map.chunks = ChunkMap::with_loaded_region(
        centre + IVec3::new(-120, -150, -120),
        centre + IVec3::new(120, 0, 120),
    );
    (tmp, paths, mods, world_map, centre)
}

/// At night, around a player in the Veil, two mist snatchers appear in it, none by day. One
/// over a player holding a torch in its off hand circles it 8 away; once the torch is gone, it
/// grabs the player, hurts it for 2 and drags it down 20 blocks in 3 s, then flees up. By day
/// they are told to sink, and are gone after 20 s.
#[test]
fn mist_snatchers_drag_down_who_holds_no_light_at_night_and_go_by_day() {
    use shared::players::inventory::OFFHAND_SLOT;
    use shared::world::ItemStack;
    let (_tmp, _paths, mut mods, mut world_map, centre) = veil_world();
    let player = centre.as_vec3() + Vec3::new(40.5, -60.0, 0.5);
    put_in(&mut world_map, 1, player);
    run(&mut mods, &mut world_map, DAY..DAY + 100);
    assert_eq!(creatures(&world_map, "abyss_snatcher"), []);
    run(&mut mods, &mut world_map, NIGHT..NIGHT + 100);
    let snatchers = creatures(&world_map, "abyss_snatcher");
    assert_eq!(snatchers.len(), 2, "{snatchers:?}");
    for &(at, _) in &snatchers {
        assert!((-90.0..=-29.0).contains(&at.y), "{at}");
        let aside = (at.xz() - player.xz()).length();
        assert!((19.0..=41.0).contains(&aside), "{at} is {aside} aside");
    }
    let ids = creature_ids(&world_map, "abyss_snatcher");
    let (near, far) = (ids[0], ids[1]);
    world_map.mobs.get_mut(&near).unwrap().position = player + Vec3::Y * 2.5;
    world_map.mobs.get_mut(&far).unwrap().position = player + Vec3::X * 30.0;
    let intent = |world_map: &ServerWorldMap| world_map.mobs[&near].intent;
    // a torch in the off hand: it circles the player 8 away
    let torch = content().item_named("torch").expect("the torch");
    let stack = ItemStack {
        item_id: torch,
        item_type: torch.get_default_type(),
        nb: 1,
    };
    let hands = &mut world_map.players.get_mut(&1).unwrap().inventory;
    hands.inner.insert(OFFHAND_SLOT, stack);
    let now = NIGHT + 100;
    run(&mut mods, &mut world_map, now..now + 8);
    let MobIntent::FlyTo(to) = intent(&world_map) else {
        panic!("{:?}", intent(&world_map));
    };
    assert!(((to.xz() - player.xz()).length() - 8.0).abs() < 0.1, "{to}");
    assert_eq!(world_map.players[&1].health, 20);
    // the torch away: grabbed and hurt, then dragged down 20 in 3 s, held where it is meanwhile
    let hands = &mut world_map.players.get_mut(&1).unwrap().inventory;
    hands.inner.remove(&OFFHAND_SLOT);
    run(&mut mods, &mut world_map, now + 8..now + 12);
    assert_eq!(world_map.players[&1].health, 18);
    run(&mut mods, &mut world_map, now + 12..now + 100);
    let dragged = world_map.players[&1].position;
    assert!((dragged.y - (player.y - 20.0)).abs() < 0.01, "{dragged}");
    assert_eq!(dragged.xz(), player.xz());
    assert_eq!(world_map.players[&1].health, 18);
    let MobIntent::FlyTo(to) = intent(&world_map) else {
        panic!("{:?}", intent(&world_map));
    };
    assert!(to.y > world_map.mobs[&near].position.y, "it flees up: {to}");
    // by day: told to sink, gone after 20 s
    run(&mut mods, &mut world_map, DAY..DAY + 8);
    for (at, intent) in creatures(&world_map, "abyss_snatcher") {
        let MobIntent::FlyTo(to) = intent else {
            panic!("{at}: {intent:?}");
        };
        assert!(to.y < at.y && to.xz() == at.xz(), "{at} told to {to}");
    }
    run(&mut mods, &mut world_map, DAY + 8..DAY + 404);
    assert_eq!(creatures(&world_map, "abyss_snatcher"), []);
    assert!(mods.take_notices().is_empty());
}

/// `abyss_world`, loaded 200 around the centre from y -112 to 112: the Veil, and over it a floor
/// of stone every 10 blocks from y -20 to 110, which holds a footing on each needle's top
/// and on the lip, where the serpent sets a caught player down.
fn serpent_world() -> (
    tempfile::TempDir,
    shared::GameFolderPaths,
    Mods,
    ServerWorldMap,
    IVec3,
) {
    let (tmp, paths, mods, mut world_map, centre) = abyss_world();
    let reach = IVec3::new(200, 0, 200);
    world_map.chunks = ChunkMap::with_loaded_region(
        centre - reach - IVec3::Y * 112,
        centre + reach + IVec3::Y * 112,
    );
    for y in (-20..=110).step_by(10) {
        let floor = centre + IVec3::Y * y;
        world_map
            .chunks
            .fill_box(floor - reach, floor + reach, named("stone"));
    }
    (tmp, paths, mods, world_map, centre)
}

/// The serpents of `world_map`: their centres.
fn serpents_at(world_map: &ServerWorldMap) -> Vec<Vec3> {
    creatures(world_map, "abyss_serpent")
        .into_iter()
        .map(|(at, _)| at)
        .collect()
}

/// Drops the player `id` 8 blocks between two looks of the gameplay (4 ticks apart) from `from`
/// at `now`, a multiple of 4: into the Veil at 40 blocks a second. Its centre afterwards.
fn fall(mods: &mut Mods, world_map: &mut ServerWorldMap, id: u64, from: Vec3, now: u64) -> Vec3 {
    world_map.players.get_mut(&id).unwrap().position = from;
    run(mods, world_map, now..now + 4);
    let into = from - Vec3::Y * 8.0;
    world_map.players.get_mut(&id).unwrap().position = into;
    run(mods, world_map, now + 4..now + 8);
    into
}

/// One Veil Serpent appears in the Veil near a player over it, by day, and no other. Fed five
/// lantern fruits by a player (each taken from the hand), it trusts them and eats no more.
/// A player it trusts who falls fast into the Veil is held where it entered, the serpent under
/// it, then set down unhurt on stone with two of air over it, over the Veil; once a day only,
/// and never a player it does not trust. What it knows is kept across a reload. At dawn it is
/// told up over the Veil's top.
#[test]
fn the_veil_serpent_is_fed_and_catches_a_trusted_faller_once_a_day() {
    use shared::world::ItemStack;
    let (_tmp, paths, mut mods, mut world_map, centre) = serpent_world();
    let over = centre.as_vec3() + Vec3::new(60.5, -25.0, 20.5);
    put_in(&mut world_map, 1, over);
    put_in(&mut world_map, 2, over + Vec3::X * 20.0);
    let noon = DAY + 6_000;
    run(&mut mods, &mut world_map, noon..noon + 100);
    let serpents = serpents_at(&world_map);
    let [serpent] = serpents[..] else {
        panic!("{serpents:?}");
    };
    let in_the_veil = f32::from(veil().bottom)..=veil_top();
    assert!(in_the_veil.contains(&serpent.y), "{serpent}");
    run(&mut mods, &mut world_map, noon + 100..noon + 400);
    assert_eq!(serpents_at(&world_map).len(), 1);
    let [(_, MobIntent::FlyTo(to))] = creatures(&world_map, "abyss_serpent")[..] else {
        panic!("{:?}", creatures(&world_map, "abyss_serpent"));
    };
    assert!(in_the_veil.contains(&to.y) && to.y < veil_top(), "{to}");

    // fed: five fruits, each from the hand, then no more
    let fruit = content()
        .item_named("abyss_lantern_fruit")
        .expect("the fruit");
    let stack = ItemStack {
        item_id: fruit,
        item_type: fruit.get_default_type(),
        nb: 7,
    };
    let feeder = world_map.players.get_mut(&1).unwrap();
    assert_eq!(feeder.inventory.add_item_to_inventory(stack), 0);
    let id = creature_ids(&world_map, "abyss_serpent")[0];
    for fed in 1..=6 {
        mods.use_mob(1, id, &mut world_map);
        assert_eq!(
            carried(&world_map, 1, "abyss_lantern_fruit"),
            7 - fed.min(5)
        );
    }

    // the one it does not trust falls on
    let into = fall(
        &mut mods,
        &mut world_map,
        2,
        over + Vec3::X * 20.0,
        noon + 400,
    );
    assert_eq!(world_map.players[&2].position, into);
    // the one it trusts is held where it entered the Veil, the serpent under it
    let into = fall(&mut mods, &mut world_map, 1, over, noon + 408);
    let held = |world_map: &ServerWorldMap| world_map.players[&1].position;
    assert_eq!(held(&world_map), into);
    run(&mut mods, &mut world_map, noon + 416..noon + 432);
    assert_eq!(held(&world_map), into);
    let serpents = serpents_at(&world_map);
    let [serpent] = serpents[..] else {
        panic!("{serpents:?}");
    };
    assert!(serpent.distance(into - Vec3::Y * 2.6) < 0.01, "{serpent}");
    // then set down on the stone, two of air over it, over the Veil, unhurt
    run(&mut mods, &mut world_map, noon + 432..noon + 440);
    let player = &world_map.players[&1];
    let feet = player.position - Vec3::Y * player.height / 2.0;
    assert!(feet.y > veil_top() + 1.0 && feet.y.fract() == 0.0, "{feet}");
    let cell = feet.floor().as_ivec3();
    assert_eq!(
        block_of(&world_map.chunks, cell - IVec3::Y),
        Some(named("stone"))
    );
    for up in 0..2 {
        let air = block_of(&world_map.chunks, cell + IVec3::Y * up);
        assert_ne!(air, Some(named("stone")), "{cell}");
    }
    assert_eq!((player.health, player.fall_distance), (20, 0.0));
    let set_down = player.position;
    run(&mut mods, &mut world_map, noon + 440..noon + 480);
    assert_eq!(held(&world_map), set_down);

    // not again this day
    let into = fall(&mut mods, &mut world_map, 1, over, noon + 480);
    run(&mut mods, &mut world_map, noon + 488..noon + 520);
    assert_eq!(held(&world_map), into);

    // what it knows is kept across a reload: the next day it catches them again
    reload_gameplay(&paths);
    mods.reload_all(&mut world_map);
    let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(told, ["Mod abyss reloaded"]);
    let next = noon + 24_000;
    let into = fall(&mut mods, &mut world_map, 1, over, next);
    assert_eq!(held(&world_map), into);
    run(&mut mods, &mut world_map, next + 8..next + 40);
    assert_ne!(held(&world_map), into);

    // at dawn, told up over the Veil's top (one appears again first: this one, still where it
    // caught the player in a world where nothing moves, was removed astray)
    let dawn = DAY + 48_000;
    run(&mut mods, &mut world_map, dawn + 280..dawn + 330);
    let [(_, MobIntent::FlyTo(to))] = creatures(&world_map, "abyss_serpent")[..] else {
        panic!("{:?}", creatures(&world_map, "abyss_serpent"));
    };
    assert!(to.y > veil_top() + 6.0, "{to}");
    assert!(mods.take_notices().is_empty());
}

/// `/summon` puts a creature of the pack where it is told, and refuses any other name.
#[test]
fn summon_puts_a_creature_of_the_abyss_at_a_point() {
    let (_tmp, _paths, mut mods, mut world_map, floor) = deep_world("grass");
    put_creative(
        &mut world_map,
        1,
        floor.as_vec3() + Vec3::new(0.5, 1.9, 0.5),
    );
    let feet = floor.as_vec3() + Vec3::new(10.5, 1.0, 4.5);
    let line = format!("summon abyss_tortoise {} {} {}", feet.x, feet.y, feet.z);
    let answer = mods.run_command(&line, 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some("Summoned abyss_tortoise"));
    let tortoises = creatures(&world_map, "abyss_tortoise");
    let [(at, _)] = tortoises[..] else {
        panic!("{tortoises:?}");
    };
    assert_eq!(at, feet + Vec3::Y * 1.1);
    let answer = mods
        .run_command("summon sheep 0 0 0", 1, &mut world_map)
        .unwrap();
    assert!(
        answer.starts_with("sheep is no creature of the Abyss"),
        "{answer}"
    );
    let answer = mods
        .run_command("summon abyss_weaver 0 0", 1, &mut world_map)
        .unwrap();
    assert_eq!(answer, "/summon <creature of the Abyss> <x> <y> <z>");
    assert!(mods.take_notices().is_empty());
}

/// Not a check: writes the engine's ground around the Abyss of the seed `ABYSS_SEED` (7 by
/// default) to the file `ABYSS_GROUND`, for the pack's example `plan`, which prints the key points
/// of its shape (`assets/content/abyss/mod/common/examples/plan.rs` says how).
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
