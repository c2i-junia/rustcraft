//! The plans of the dungeons, written as layers of characters like the pieces of the villages:
//! seen from above with the door toward `-Z`, each layer a list of rows from the front, from the
//! lowest layer up.

use bevy::prelude::*;
use shared::world::signal::state;
use shared::world::{BlockDirection, BlockId, Container, ItemId, ItemStack, MobKind};

use super::super::PositionRandom;
use super::DungeonKind;

/// What a character of a layer stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cell {
    /// What is there is left.
    Leave,
    Air,
    /// Air, where a hostile of the dungeon appears.
    Guard(MobKind),
    /// Air, where the guardian of the dungeon appears (`mob::guardians`): one per plan, in its
    /// main hall, with room above for the tallest.
    Guardian,
    /// Worn stone, see `masonry`.
    Masonry,
    /// Worn stone that only stands as high as what is left of its column.
    Ruined,
    /// The broken paving of a courtyard.
    Paving,
    Block(BlockId, BlockDirection),
    /// A block with its state (`BlockData::level`): a lever fixed on a wall.
    Signal(BlockId, BlockDirection, u8),
    /// An ejector facing its direction, and what it holds: a trap of a great structure.
    Ejector(BlockDirection, Arming),
    /// A chest of the vault of a great structure (`loot::vault`).
    Vault,
}

/// What an ejector of a trap holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arming {
    /// Arrows, which it shoots.
    Arrows,
    /// A bucket of water, which it pours.
    Water,
    /// Nothing: it only looks like the others.
    Empty,
}

impl Arming {
    /// The contents of an ejector armed so, its draws from `random`.
    pub fn fill(self, random: &PositionRandom<3>, salt: u64) -> Container {
        let mut container = Container::default();
        let stack = match self {
            Arming::Arrows => Some((ItemId::Arrow, 8 + random.below(salt, 9) as u32)),
            Arming::Water => Some((ItemId::WaterBucket, 1)),
            Arming::Empty => None,
        };
        if let Some((item, nb)) = stack {
            container.slots[0] = Some(ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb,
            });
        }
        container
    }
}

/// The block of the content files named `name`.
fn named(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap_or_else(|| panic!("no block {name}"))
}

/// The cell a character stands for.
fn cell(c: char) -> Cell {
    use BlockDirection::*;
    let block = |id| Cell::Block(id, Front);
    match c {
        ' ' => Cell::Leave,
        '.' => Cell::Air,
        'W' => Cell::Masonry,
        '#' => Cell::Ruined,
        '%' => Cell::Paving,
        'b' => Cell::Guard(MobKind::Bramble),
        'g' => Cell::Guard(MobKind::Gnawer),
        'r' => Cell::Guard(MobKind::Roller),
        'c' => Cell::Guard(MobKind::Cinderling),
        'G' => Cell::Guardian,
        'h' => block(BlockId::HewnStone),
        'l' => block(BlockId::HewnStoneSlab),
        'S' => block(BlockId::Slate),
        'P' => block(BlockId::Limestone),
        'B' => block(BlockId::BrickWall),
        'O' => block(BlockId::Obsidian),
        'I' => block(BlockId::BronzeBlock),
        'D' => block(BlockId::GoldBlock),
        'N' => block(BlockId::Grass),
        't' => block(BlockId::TallGrass),
        'C' => block(BlockId::Chest),
        'A' => block(BlockId::Barrel),
        'L' => block(BlockId::Lantern),
        'u' => block(BlockId::UnlitCampfire),
        '~' => block(BlockId::Lava),
        // a ladder against the wall behind it
        'X' => Cell::Block(BlockId::Ladder, Back),
        // The great structures (`great`)
        'd' => Cell::Guard(MobKind::Dunelurker),
        '&' => Cell::Guard(MobKind::Drowner),
        'w' => block(BlockId::Water),
        's' => block(BlockId::Sand),
        'Y' => block(BlockId::Cactus),
        'H' => block(named("bookshelf")),
        'i' => block(named("glowcrystal")),
        'R' => block(named("chiseled_limestone")),
        'm' => block(named("polished_limestone")),
        'x' => block(named("polished_slate")),
        'z' => block(named("chiseled_slate")),
        'j' => block(BlockId::CobbledGloomrock),
        'y' => block(named("yellow_terracotta")),
        'o' => block(named("orange_terracotta")),
        'T' => block(BlockId::Terracotta),
        'q' => block(named("pink_terracotta")),
        'e' => block(named("cyan_terracotta")),
        'f' => block(named("light_blue_terracotta")),
        'n' => block(BlockId::Glass),
        // the unbreakable stone of the vaults, and their door, which only the signal opens
        'Q' => block(named("wardstone")),
        'V' => block(named("vault_door")),
        'v' => block(named("vault_door_top")),
        // a lever on the wall behind it, or on the wall before it (inside a vault)
        'K' => Cell::Signal(BlockId::Lever, Back, state::ON_WALL),
        'k' => Cell::Signal(BlockId::Lever, Front, state::ON_WALL),
        'p' => block(BlockId::PressurePlate),
        '+' => block(BlockId::CopperWire),
        // ejectors: armed with arrows toward the front, empty, pouring water, and armed toward
        // the right and the left
        'E' => Cell::Ejector(Front, Arming::Arrows),
        'U' => Cell::Ejector(Front, Arming::Empty),
        'F' => Cell::Ejector(Front, Arming::Water),
        ')' => Cell::Ejector(Right, Arming::Arrows),
        '(' => Cell::Ejector(Left, Arming::Arrows),
        'Z' => Cell::Vault,
        _ => panic!("no cell for {c:?}"),
    }
}

type Layers = &'static [&'static [&'static str]];

/// A dungeon, as layers of characters (see the module).
pub struct Blueprint {
    /// The height of the first layer above the floor of the door.
    pub lowest: i32,
    /// The column of the front row the door is in.
    pub door: i32,
    pub layers: Layers,
}

impl Blueprint {
    pub fn of(kind: DungeonKind) -> &'static Blueprint {
        match kind {
            DungeonKind::Ruin => &RUIN,
            DungeonKind::Crypt => &CRYPT,
            DungeonKind::Sanctuary => &SANCTUARY,
            great => super::great::blueprint(great),
        }
    }

    /// Width along x and depth along z.
    pub fn size(&self) -> (i32, i32) {
        let layer = self.layers[0];
        (layer[0].len() as i32, layer.len() as i32)
    }

    /// Its cells, by their position from the first column of the lowest layer.
    pub fn cells(&self) -> impl Iterator<Item = (IVec3, Cell)> {
        self.layers.iter().enumerate().flat_map(|(y, layer)| {
            layer.iter().enumerate().flat_map(move |(z, row)| {
                row.chars()
                    .enumerate()
                    .map(move |(x, c)| (IVec3::new(x as i32, y as i32, z as i32), cell(c)))
            })
        })
    }
}

/// A roofless hall with broken walls, and a cellar a ladder goes down to.
static RUIN: Blueprint = Blueprint {
    lowest: -5,
    door: 7,
    layers: &[
        &[
            "               ",
            "               ",
            "               ",
            "               ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "    WWWWWWW    ",
            "               ",
            "               ",
            "               ",
            "               ",
        ],
        &[
            "               ",
            "               ",
            "               ",
            "               ",
            "    WWWWWWW    ",
            "    WAA..CW    ",
            "    W..g..W    ",
            "    W.....W    ",
            "    WCg..gW    ",
            "    W..X..W    ",
            "    WWWWWWW    ",
            "               ",
            "               ",
            "               ",
            "               ",
        ],
        &[
            "               ",
            "               ",
            "               ",
            "               ",
            "    WWWWWWW    ",
            "    Wl....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W..X..W    ",
            "    WWWWWWW    ",
            "               ",
            "               ",
            "               ",
            "               ",
        ],
        &[
            "               ",
            "               ",
            "               ",
            "               ",
            "    WWWWWWW    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W..X..W    ",
            "    WWWWWWW    ",
            "               ",
            "               ",
            "               ",
            "               ",
        ],
        &[
            "               ",
            "               ",
            "               ",
            "               ",
            "    WWWWWWW    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W.....W    ",
            "    W..X..W    ",
            "    WWWWWWW    ",
            "               ",
            "               ",
            "               ",
            "               ",
        ],
        &[
            "WWWWWWWhWWWWWWW",
            "W%%%%%%h%%%%%%W",
            "W%%%%%Nh%%%%%%W",
            "W%%%%%%%%%%%%%W",
            "W%%%WWWWWWW%N%W",
            "W%N%WWWWWWW%%%W",
            "W%%%WWWWWWW%%%W",
            "W%%%WWWWWWW%%%W",
            "W%%%WWWWWWW%%%W",
            "WN%%WWWXWWW%%NW",
            "W%%%WWWWWWW%%%W",
            "W%%%%%%%%%%%%%W",
            "W%%%%N%%%%%%%%W",
            "W%%%%%%%%%N%%%W",
            "WWWWWWWWWWWWWWW",
        ],
        &[
            "######..#######",
            "#.............#",
            "#.....t.......#",
            "#..#.......#..#",
            "#...........t.#",
            "#.tb..........#",
            "#......u.......",
            "#......G.##.b..",
            "#.b.#..........",
            "#t...........t#",
            "#.............#",
            "#..#.......#..#",
            "#A...t..b.....#",
            "#.........t..C#",
            "###############",
        ],
        &[
            "###.##..###.###",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "..............#",
            "#.............#",
            "#..............",
            "#..............",
            "#..............",
            "#.............#",
            "..............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "####.#####.####",
        ],
        &[
            "###.##..###.###",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "..............#",
            "#.............#",
            "#..............",
            "#..............",
            "#..............",
            "#.............#",
            "..............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "####.#####.####",
        ],
        &[
            "#######.#######",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "#..............",
            "#..............",
            "#..............",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "###############",
        ],
        &[
            "#######.#######",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "#..............",
            "#..............",
            "#..............",
            "#.............#",
            "#.............#",
            "#..#.......#..#",
            "#.............#",
            "#.............#",
            "###############",
        ],
    ],
};

/// A nave between two rows of tombs, and a chamber behind it.
static CRYPT: Blueprint = Blueprint {
    lowest: 0,
    door: 5,
    layers: &[
        &[
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWhWWWWW",
            "WWWWWWWWWWW",
        ],
        &[
            "WWWWW.WWWWW",
            "WWWWW.WWWWW",
            "W.........W",
            "W.P..g..P.W",
            "W..S...S..W",
            "W..S...S.gW",
            "W.P..G..P.W",
            "W..S.g.S..W",
            "Wg.S...S..W",
            "W.P.....P.W",
            "W.g..g....W",
            "WWWWW.WWWWW",
            "WWWWW.WWWWW",
            "WA........W",
            "W.........W",
            "WC..PSP..CW",
            "WWWWWWWWWWW",
        ],
        &[
            "WWWWW.WWWWW",
            "WWWWW.WWWWW",
            "W.........W",
            "W.P.....P.W",
            "W..l...l..W",
            "W..l...l..W",
            "W.P.....P.W",
            "W..l...l..W",
            "W..l...l..W",
            "W.P.....P.W",
            "W.........W",
            "WWWWW.WWWWW",
            "WWWWW.WWWWW",
            "W.........W",
            "W.........W",
            "W...lLl...W",
            "WWWWWWWWWWW",
        ],
        &[
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "W.........W",
            "W.P.....P.W",
            "W.........W",
            "W.........W",
            "W.P.....P.W",
            "W.........W",
            "W.........W",
            "W.P.....P.W",
            "W.........W",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "W.........W",
            "W.........W",
            "W.........W",
            "WWWWWWWWWWW",
        ],
        &[
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWW...WWWW",
            "WWWWPPPWWWW",
            "WWWW...WWWW",
            "WWWW...WWWW",
            "WWWWPPPWWWW",
            "WWWW...WWWW",
            "WWWW...WWWW",
            "WWWWPPPWWWW",
            "WWWW...WWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWW...WWWW",
            "WWWW...WWWW",
            "WWWW...WWWW",
            "WWWWWWWWWWW",
        ],
        &[
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
            "WWWWWWWWWWW",
        ],
    ],
};

/// A hall of obsidian pillars between two channels of lava, an altar at its end.
static SANCTUARY: Blueprint = Blueprint {
    lowest: -1,
    door: 8,
    layers: &[
        &[
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
            "SSSSSSSSSSSSSSSSS",
        ],
        &[
            "BBBBBBBBOBBBBBBBB",
            "BSSSSShSBShSSSSSB",
            "BSSSSSShBhSSSSSSB",
            "BSSSSShSOShSSSSSB",
            "BSSS~SShBhSS~SSSB",
            "BSSS~ShSBShS~SSSB",
            "BSSS~SShOhSS~SSSB",
            "BSSS~ShSBShS~SSSB",
            "BSSS~SShBhSS~SSSB",
            "BSSS~ShSOShS~SSSB",
            "BSSS~SShBhSS~SSSB",
            "BSSS~ShSBShS~SSSB",
            "BSSS~SShOhSS~SSSB",
            "BSSSSShSBShSSSSSB",
            "BSSSSSShBhSSSSSSB",
            "BSSSSShSOShSSSSSB",
            "BBBBBBBBBBBBBBBBB",
        ],
        &[
            "BBBBBBBB.BBBBBBBB",
            "B...............B",
            "B..O.........O..B",
            "B...............B",
            "B.r...O...O...r.B",
            "B...............B",
            "B.......c.......B",
            "B...............B",
            "BC....O.G.O....CB",
            "B...............B",
            "B.......c.......B",
            "B...............B",
            "B.r...O...O...r.B",
            "B......lll......B",
            "B..O...ICI...O..B",
            "B...............B",
            "BBBBBBBBBBBBBBBBB",
        ],
        &[
            "BBBBBBBB.BBBBBBBB",
            "B...............B",
            "B..O.........O..B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B...............B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B...............B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B..O.........O..B",
            "B.......D.......B",
            "BBBBBBBBBBBBBBBBB",
        ],
        &[
            "BBBBBBBBBBBBBBBBB",
            "B...............B",
            "B..O.........O..B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B...............B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B...............B",
            "B...............B",
            "B.....O...O.....B",
            "B...............B",
            "B..O.........O..B",
            "B...............B",
            "BBBBBBBBBBBBBBBBB",
        ],
        &[
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "B..O.........O..B",
            "B...............B",
            "BBBBBBBBBBBBBBBBB",
            "B...............B",
            "B...............B",
            "B...............B",
            "BBBBBBBBOBBBBBBBB",
            "B...............B",
            "B...............B",
            "B...............B",
            "BBBBBBBBBBBBBBBBB",
            "B...............B",
            "B..O.........O..B",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
        ],
        &[
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
            "BBBBBBBBBBBBBBBBB",
        ],
    ],
};
