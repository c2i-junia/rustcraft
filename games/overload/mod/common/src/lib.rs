//! Overload (Surcharge) without the engine: the arena over the void, the energy crystals and
//! their spots, each player's overload clock, the levels of the overload, the scoring, the
//! medals of a run alone and the standings of a round of several, tested natively.
//!
//! The arena (`map`) is a hub with a campfire whose thermal rises over it, a ring of six islands
//! (three low ones with a campfire, three high ones with a chimney of wall-kick walls), three
//! upper islands, a crown, broken bridges from the hub to the low islands and arches from each
//! high island to the next high one. The crystals sit on the spots of `spots`: the standard ones
//! (cyan) a jump from a floor, the overcharged ones (ember) high up or over the void.
//!
//! Each player's clock (`Clock`) starts at `START_MS` and drains every tick, faster at each level
//! of the overload (`level`, one every `LEVEL_SECS` of the round), and a crystal grabbed gives it
//! time back (`Kind::bonus_ms`, up to `CAP_MS`) and points, more at a higher level and along a
//! chain of crystals grabbed close together (`points`). A clock that runs out, or a fall into the
//! void, puts the player out.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

pub const TICKS_PER_SECOND: u64 = 20;
/// A tick of the server, in microseconds of the clocks.
pub const TICK_US: u64 = 50_000;

// ---------------------------------------------------------------------------------------------
// The arena

/// The top of the hub, where the round starts.
pub const HUB_Y: i32 = 64;
/// The hub's radius.
pub const HUB_RADIUS: i32 = 5;
/// The feet under this height fell into the void: out.
pub const FALL_Y: f32 = 40.0;
/// The floor of the glass box where the players wait and those out watch, north of the arena.
pub const BOX_Y: i32 = 100;
pub const BOX_CENTRE: [i32; 2] = [0, 40];
pub const BOX_HALF: i32 = 4;
/// The feet of a player waiting in the box, and of one out.
pub const WAITING_SPAWN: [f32; 3] = [
    BOX_CENTRE[0] as f32 + 0.5,
    BOX_Y as f32 + 1.0,
    BOX_CENTRE[1] as f32 + 0.5,
];
/// The middle of the arena, which the intro's camera turns about, and how far its sides are.
pub const STAGE: [f32; 3] = [0.5, 74.0, 0.5];
pub const STAGE_RADIUS: f32 = 24.0;
/// The height of a player, and its half width, as the server's.
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_HALF_WIDTH: f32 = 0.3;

/// The blocks of the arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    /// The underside of the islands.
    Rock,
    /// The top of a high island and of an upper one.
    Top,
    /// The top of the hub.
    Hub,
    /// The gold ring of the hub and the crown.
    Gold,
    /// The top of a low island, whose campfire lifts a glider.
    Warm,
    /// The walls of a chimney, kicked off.
    Kick,
    /// A broken bridge.
    Bridge,
    /// An arch.
    Arch,
    /// The fire of a thermal.
    Campfire,
    /// The walls and the roof of the box.
    Glass,
    /// The floor of the box.
    BoxFloor,
}

impl Block {
    pub const ALL: [Block; 11] = [
        Block::Rock,
        Block::Top,
        Block::Hub,
        Block::Gold,
        Block::Warm,
        Block::Kick,
        Block::Bridge,
        Block::Arch,
        Block::Campfire,
        Block::Glass,
        Block::BoxFloor,
    ];

    /// The block of the content.
    pub fn name(self) -> &'static str {
        match self {
            Block::Rock => "slate",
            Block::Top => "polished_basalt",
            Block::Hub => "black_concrete",
            Block::Gold => "gold_block",
            Block::Warm => "orange_concrete",
            Block::Kick => "purple_concrete",
            Block::Bridge => "gray_concrete",
            Block::Arch => "white_concrete",
            Block::Campfire => "campfire",
            Block::Glass => "glass",
            Block::BoxFloor => "black_concrete",
        }
    }

    /// Whether a player stands on it.
    pub fn is_floor(self) -> bool {
        !matches!(self, Block::Campfire | Block::Glass)
    }
}

/// What an island is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandKind {
    /// The middle, where the round starts, its campfire under the crown.
    Hub,
    /// A low island of the ring, with a campfire: its thermal lifts a glider and fills the
    /// Rocket Boots of one falling over it.
    Thermal,
    /// A high island of the ring, with a chimney of two walls to kick up between.
    High,
    /// An island over the ring, between two of its islands.
    Upper,
    /// The crown, high over the hub's side.
    Crown,
}

/// A disk of blocks over the void, its underside tapering below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Island {
    pub centre: [i32; 2],
    pub top: i32,
    pub radius: i32,
    pub kind: IslandKind,
}

impl Island {
    /// Whether the column `(x, z)` is in its disk of radius `radius`.
    fn holds(&self, x: i32, z: i32, radius: i32) -> bool {
        let (dx, dz) = (x - self.centre[0], z - self.centre[1]);
        dx * dx + dz * dz <= radius * radius + radius
    }

    /// The feet of a player standing at its middle.
    pub fn feet(&self) -> [f32; 3] {
        [
            self.centre[0] as f32 + 0.5,
            self.top as f32 + 1.0,
            self.centre[1] as f32 + 0.5,
        ]
    }
}

/// The ring of six islands about the hub, by their bearing from the east, every 60°: a low one
/// with a thermal, then a high one with a chimney, and so on.
pub const RING: [([i32; 2], i32); 6] = [
    ([17, 0], 61),
    ([9, 15], 69),
    ([-8, 15], 59),
    ([-17, 0], 67),
    ([-8, -15], 60),
    ([9, -15], 71),
];
/// The radius of an island of the ring.
pub const RING_RADIUS: i32 = 3;
/// The three upper islands, between a low island of the ring and the high one after it.
pub const UPPER: [[i32; 2]; 3] = [[9, 5], [-9, 6], [0, -10]];
pub const UPPER_TOP: i32 = 78;
/// The crown, off the middle of the hub so that the thermal under it stays open.
pub const CROWN: [i32; 2] = [5, -5];
pub const CROWN_TOP: i32 = 86;
/// How high the walls of a chimney rise over their island.
pub const CHIMNEY_HEIGHT: i32 = 12;
/// How far apart the two walls of a chimney stand: the air between them is one less.
pub const CHIMNEY_GAP: i32 = 4;

/// Every island of the arena: the hub, the ring, the upper ones and the crown.
pub fn islands() -> Vec<Island> {
    let mut all = vec![Island {
        centre: [0, 0],
        top: HUB_Y,
        radius: HUB_RADIUS,
        kind: IslandKind::Hub,
    }];
    for (index, (centre, top)) in RING.into_iter().enumerate() {
        all.push(Island {
            centre,
            top,
            radius: RING_RADIUS,
            kind: if index % 2 == 0 {
                IslandKind::Thermal
            } else {
                IslandKind::High
            },
        });
    }
    for centre in UPPER {
        all.push(Island {
            centre,
            top: UPPER_TOP,
            radius: 2,
            kind: IslandKind::Upper,
        });
    }
    all.push(Island {
        centre: CROWN,
        top: CROWN_TOP,
        radius: 2,
        kind: IslandKind::Crown,
    });
    all
}

/// A walk of blocks one wide from `from` to `to`, rising `rise` blocks at its middle (an arch),
/// or level with gaps in it (a broken bridge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Path {
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub rise: i32,
    pub broken: bool,
}

/// Of a broken bridge, out of each `BRIDGE_PERIOD` cells along it, the last `BRIDGE_GAP` are a gap.
pub const BRIDGE_PERIOD: usize = 5;
pub const BRIDGE_GAP: usize = 2;
/// How high an arch rises at its middle over the line between its ends.
pub const ARCH_RISE: i32 = 5;

impl Path {
    /// The cells along it, from `from`, and whether each is laid (not a gap of a bridge).
    pub fn cells(&self) -> Vec<([i32; 3], bool)> {
        let [x0, y0, z0] = self.from;
        let [x1, y1, z1] = self.to;
        let steps = (x1 - x0).abs().max((z1 - z0).abs()).max(1);
        (0..=steps)
            .map(|step| {
                let t = step as f32 / steps as f32;
                let lerp = |a: i32, b: i32| a as f32 + (b - a) as f32 * t;
                let arc = self.rise as f32 * (std::f32::consts::PI * t).sin();
                let at = [
                    lerp(x0, x1).round() as i32,
                    (lerp(y0, y1) + arc).round() as i32,
                    lerp(z0, z1).round() as i32,
                ];
                let step = step as usize;
                // the first and the last cells, against the islands, are always laid
                let gap = self.broken
                    && step > 1
                    && step + 2 < steps as usize
                    && step % BRIDGE_PERIOD >= BRIDGE_PERIOD - BRIDGE_GAP;
                (at, !gap)
            })
            .collect()
    }

    /// The laid cell nearest its middle.
    pub fn middle(&self) -> [i32; 3] {
        let cells = self.cells();
        let half = cells.len() / 2;
        (0..cells.len())
            .flat_map(|off| [half + off, half.wrapping_sub(off)])
            .find_map(|index| cells.get(index).filter(|(_, laid)| *laid))
            .map_or(cells[half].0, |(at, _)| *at)
    }
}

/// The point at `distance` from the middle of `island` toward `toward`, on its top.
fn edge_toward(island: &Island, toward: [i32; 2], distance: f32) -> [i32; 3] {
    let (dx, dz) = (
        (toward[0] - island.centre[0]) as f32,
        (toward[1] - island.centre[1]) as f32,
    );
    let length = dx.hypot(dz).max(1.0);
    [
        island.centre[0] + (dx / length * distance).round() as i32,
        island.top,
        island.centre[1] + (dz / length * distance).round() as i32,
    ]
}

/// The paths of the arena: a broken bridge from the hub to each low island of the ring, and an
/// arch from each high island to the next high one, the three over the hub.
pub fn paths() -> Vec<Path> {
    let all = islands();
    let hub = all[0];
    let ring = &all[1..=RING.len()];
    let mut paths = Vec::new();
    for (index, island) in ring.iter().enumerate() {
        match island.kind {
            IslandKind::Thermal => paths.push(Path {
                from: edge_toward(&hub, island.centre, HUB_RADIUS as f32),
                to: edge_toward(island, hub.centre, RING_RADIUS as f32),
                rise: 0,
                broken: true,
            }),
            _ => {
                let next = &ring[(index + 2) % ring.len()];
                paths.push(Path {
                    from: edge_toward(island, next.centre, RING_RADIUS as f32),
                    to: edge_toward(next, island.centre, RING_RADIUS as f32),
                    rise: ARCH_RISE,
                    broken: false,
                });
            }
        }
    }
    paths
}

/// The two walls of the chimney of a high island, across the line from the hub, rising
/// `CHIMNEY_HEIGHT` over its top: each cell of them.
pub fn chimney(island: &Island) -> Vec<[i32; 3]> {
    let [cx, cz] = island.centre;
    // the walls stand across the bearing of the island, so that one kicks up facing out
    let along_x = island.centre[0].abs() >= island.centre[1].abs();
    let half = CHIMNEY_GAP / 2;
    let mut cells = Vec::new();
    for y in island.top + 1..=island.top + CHIMNEY_HEIGHT {
        for side in [-half, half] {
            for across in -1..=1 {
                cells.push(if along_x {
                    [cx + side, y, cz + across]
                } else {
                    [cx + across, y, cz + side]
                });
            }
        }
    }
    cells
}

/// The arena, cell by cell, as the worldgen lays it.
#[derive(Clone, Debug, Default)]
pub struct Map {
    cells: HashMap<[i32; 3], Block>,
}

impl Map {
    fn set(&mut self, at: [i32; 3], block: Block) {
        self.cells.insert(at, block);
    }

    /// The block at `at`, none for air.
    pub fn get(&self, at: [i32; 3]) -> Option<Block> {
        self.cells.get(&at).copied()
    }

    /// Every cell laid.
    pub fn cells(&self) -> impl Iterator<Item = ([i32; 3], Block)> + '_ {
        self.cells.iter().map(|(&at, &block)| (at, block))
    }

    /// The top of the highest floor of column `(x, z)` at `y` or under it.
    pub fn floor_under(&self, x: i32, y: i32, z: i32) -> Option<i32> {
        let bottom = FALL_Y as i32;
        (bottom..=y)
            .rev()
            .find(|&y| self.get([x, y, z]).is_some_and(Block::is_floor))
    }

    /// The top of the highest floor of column `(x, z)`.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.floor_under(x, BOX_Y + 8, z)
    }
}

/// The arena: its islands, their campfires and chimneys, its paths, and the box.
pub fn map() -> Map {
    let mut map = Map::default();
    for island in islands() {
        let [cx, cz] = island.centre;
        let r = island.radius;
        for x in cx - r..=cx + r {
            for z in cz - r..=cz + r {
                if !island.holds(x, z, r) {
                    continue;
                }
                let rim = !island.holds(x, z, r - 1);
                let top = match island.kind {
                    IslandKind::Hub if rim => Block::Gold,
                    IslandKind::Hub => Block::Hub,
                    IslandKind::Crown => Block::Gold,
                    IslandKind::Thermal => Block::Warm,
                    IslandKind::High | IslandKind::Upper => Block::Top,
                };
                map.set([x, island.top, z], top);
                // the underside tapers, a block narrower each block down
                for depth in 1..r {
                    if island.holds(x, z, r - depth) {
                        map.set([x, island.top - depth, z], Block::Rock);
                    }
                }
            }
        }
        match island.kind {
            IslandKind::Hub | IslandKind::Thermal => {
                map.set([cx, island.top + 1, cz], Block::Campfire);
            }
            IslandKind::High => {
                for at in chimney(&island) {
                    map.set(at, Block::Kick);
                }
            }
            _ => {}
        }
    }
    for path in paths() {
        let block = if path.broken {
            Block::Bridge
        } else {
            Block::Arch
        };
        for (at, laid) in path.cells() {
            if laid && map.get(at).is_none() {
                map.set(at, block);
            }
        }
    }
    let [bx, bz] = BOX_CENTRE;
    for x in bx - BOX_HALF..=bx + BOX_HALF {
        for z in bz - BOX_HALF..=bz + BOX_HALF {
            map.set([x, BOX_Y, z], Block::BoxFloor);
            map.set([x, BOX_Y + 4, z], Block::Glass);
            let wall = (x - bx).abs() == BOX_HALF || (z - bz).abs() == BOX_HALF;
            if wall {
                for y in BOX_Y + 1..BOX_Y + 4 {
                    map.set([x, y, z], Block::Glass);
                }
            }
        }
    }
    map
}

/// The box of chunks the worldgen lays, its corners.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-24, 48, -24],
        [23, BOX_Y + 8, BOX_CENTRE[1] + BOX_HALF + 4],
    )
}

/// Where player `index` of `players` starts, on a ring about the hub's campfire, and its yaw in
/// degrees (0 toward -z, 90 toward -x) facing out.
pub fn start(index: usize, players: usize) -> ([f32; 3], f32) {
    let turn = std::f32::consts::TAU * index as f32 / players.max(1) as f32;
    let distance = 3.0;
    let (x, z) = (turn.cos() * distance, turn.sin() * distance);
    // facing out: the yaw of the direction (x, z), 0 toward -z, growing toward -x
    let yaw = (-x).atan2(-z).to_degrees();
    ([x + 0.5, HUB_Y as f32 + 1.0, z + 0.5], yaw)
}

// ---------------------------------------------------------------------------------------------
// The crystals

/// The kinds of energy crystals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// Cyan, a jump from a floor.
    Standard,
    /// Ember, high up or over the void: a chain of moves to reach.
    Overcharged,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Standard, Kind::Overcharged];

    /// The block it is drawn as: a lantern, whose light is seen from afar.
    pub fn block(self) -> &'static str {
        match self {
            Kind::Standard => "cyan_lantern",
            Kind::Overcharged => "orange_lantern",
        }
    }

    /// The time it gives back to the clock.
    pub fn bonus_ms(self) -> u64 {
        match self {
            Kind::Standard => 2_000,
            Kind::Overcharged => 4_000,
        }
    }

    /// Its points at the first level, out of a chain.
    pub fn base_points(self) -> u64 {
        match self {
            Kind::Standard => 100,
            Kind::Overcharged => 300,
        }
    }
}

/// A place a crystal may sit: its cell, in the air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub at: [i32; 3],
    pub kind: Kind,
}

impl Spot {
    /// The middle of its cell.
    pub fn centre(&self) -> [f32; 3] {
        self.at.map(|c| c as f32 + 0.5)
    }
}

/// How high over a floor a standard crystal floats, and how high over its island an
/// overcharged one does over a thermal.
pub const STANDARD_LIFT: i32 = 2;
pub const THERMAL_LIFT: i32 = 18;
/// How far over the higher of two neighbour islands an overcharged crystal floats between them.
pub const VOID_LIFT: i32 = 4;

/// Every spot of the arena. Standard: over the hub, over each island of the ring and each upper
/// island, over the middle of each path. Overcharged: over the crown, over the top of each
/// chimney, high in each thermal, and over the void halfway between two islands of the ring.
pub fn spots() -> Vec<Spot> {
    let all = islands();
    let standard = |at| Spot {
        at,
        kind: Kind::Standard,
    };
    let overcharged = |at| Spot {
        at,
        kind: Kind::Overcharged,
    };
    let mut spots = Vec::new();
    for island in &all {
        let [cx, cz] = island.centre;
        let lift = island.top + STANDARD_LIFT;
        match island.kind {
            IslandKind::Hub => {
                // about the campfire, off the starting ring
                for [dx, dz] in [[0, 3], [-3, -1], [3, -2]] {
                    spots.push(standard([cx + dx, lift, cz + dz]));
                }
            }
            // beside the campfire, out of its thermal's middle column
            IslandKind::Thermal => {
                spots.push(standard([cx + 2, lift, cz]));
                spots.push(overcharged([cx + 1, island.top + THERMAL_LIFT, cz + 1]));
            }
            IslandKind::High => {
                spots.push(standard([cx, lift, cz]));
                spots.push(overcharged([cx, island.top + CHIMNEY_HEIGHT + 1, cz]));
            }
            IslandKind::Upper => spots.push(standard([cx, lift, cz])),
            IslandKind::Crown => spots.push(overcharged([cx, lift, cz])),
        }
    }
    for path in paths() {
        let [x, y, z] = path.middle();
        spots.push(standard([x, y + STANDARD_LIFT, z]));
    }
    let ring = &all[1..=RING.len()];
    for (index, island) in ring.iter().enumerate() {
        let next = &ring[(index + 1) % ring.len()];
        let [x, z] = [
            (island.centre[0] + next.centre[0]) / 2,
            (island.centre[1] + next.centre[1]) / 2,
        ];
        spots.push(overcharged([x, island.top.max(next.top) + VOID_LIFT, z]));
    }
    spots
}

/// How far from a crystal's middle a player's body grabs it.
pub const REACH: f32 = 1.0;

/// Whether the body of a player whose feet are at `feet` grabs the crystal at `spot`: the middle
/// of its cell within `REACH` of the player's box.
pub fn touches(spot: &Spot, feet: [f32; 3]) -> bool {
    distance_to_body(spot.centre(), feet) <= REACH
}

/// How far `point` is from the box of a player whose feet are at `feet`.
fn distance_to_body(point: [f32; 3], feet: [f32; 3]) -> f32 {
    let low = [
        feet[0] - PLAYER_HALF_WIDTH,
        feet[1],
        feet[2] - PLAYER_HALF_WIDTH,
    ];
    let high = [
        feet[0] + PLAYER_HALF_WIDTH,
        feet[1] + PLAYER_HEIGHT,
        feet[2] + PLAYER_HALF_WIDTH,
    ];
    let mut squared = 0.0;
    for axis in 0..3 {
        let out = (low[axis] - point[axis])
            .max(point[axis] - high[axis])
            .max(0.0);
        squared += out * out;
    }
    squared.sqrt()
}

/// Who grabs which crystal this tick: for each crystal on `active` (indices of `spots`), the
/// player of `feet` (by index, `None` for one not in play) whose body is the nearest to it among
/// those that touch it; a tie goes to the first. A player may grab several at once.
pub fn captures(
    spots: &[Spot],
    active: &[usize],
    feet: &[Option<[f32; 3]>],
) -> Vec<(usize, usize)> {
    let mut grabbed = Vec::new();
    for &spot in active {
        let crystal = &spots[spot];
        let nearest = feet
            .iter()
            .enumerate()
            .filter_map(|(player, at)| Some((player, (*at)?)))
            .filter(|&(_, at)| touches(crystal, at))
            .map(|(player, at)| (player, distance_to_body(crystal.centre(), at)))
            .fold(
                None::<(usize, f32)>,
                |best, (player, distance)| match best {
                    Some((_, least)) if least <= distance => best,
                    _ => Some((player, distance)),
                },
            );
        if let Some((player, _)) = nearest {
            grabbed.push((spot, player));
        }
    }
    grabbed
}

/// How many crystals of `kind` shine at once for `players` in play at `level`: the standard ones
/// more with more players, the overcharged ones more as the overload climbs. Never all the spots
/// of a kind, so that a crystal grabbed comes back elsewhere.
pub fn wanted(kind: Kind, players: usize, level: u32, spots: &[Spot]) -> usize {
    let of_kind = spots.iter().filter(|spot| spot.kind == kind).count();
    let wanted = match kind {
        Kind::Standard => 3 + 2 * players,
        Kind::Overcharged => 1 + level.saturating_sub(1) as usize / 3,
    };
    wanted.min(of_kind.saturating_sub(2))
}

/// A crystal comes back no nearer than this to a player in play.
pub const RESPAWN_CLEARANCE: f32 = 4.0;

/// A spot of `kind` for a new crystal: none of `active`, not `last` (where one was just
/// grabbed), and away from the players at `feet`, if one is; else any free one. `roll` picks
/// among them.
pub fn pick(
    spots: &[Spot],
    kind: Kind,
    active: &[usize],
    last: &[usize],
    feet: &[[f32; 3]],
    roll: u64,
) -> Option<usize> {
    let free: Vec<usize> = (0..spots.len())
        .filter(|index| spots[*index].kind == kind && !active.contains(index))
        .collect();
    let clear: Vec<usize> = free
        .iter()
        .copied()
        .filter(|index| !last.contains(index))
        .filter(|index| {
            feet.iter()
                .all(|&at| distance_to_body(spots[*index].centre(), at) > RESPAWN_CLEARANCE)
        })
        .collect();
    let from = if clear.is_empty() { &free } else { &clear };
    (!from.is_empty()).then(|| from[(roll % from.len() as u64) as usize])
}

/// A small generator of numbers, seeded by the round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^ (h >> 31)
    }
}

// ---------------------------------------------------------------------------------------------
// The clock and the overload

/// The clock of a player at the start of the round.
pub const START_MS: u64 = 10_000;
/// The most a clock holds.
pub const CAP_MS: u64 = 15_000;
/// Under this time left, the clock is red and beeps each second.
pub const WARN_MS: u64 = 3_000;
/// A level of the overload every so many seconds of the round.
pub const LEVEL_SECS: u64 = 20;
pub const MAX_LEVEL: u32 = 10;
/// How much faster a clock drains at each level, in percent of the first's.
pub const DRAIN_STEP_PERCENT: u64 = 12;
/// A crystal grabbed within this time of the one before goes on the chain.
pub const CHAIN_WINDOW_TICKS: u64 = 4 * TICKS_PER_SECOND;
/// The chain adds a tenth of the points per crystal on it, up to this many tenths.
pub const CHAIN_MAX_BONUS: u32 = 10;

/// The level of the overload after `ticks` of the round, from 1.
pub fn level(ticks: u64) -> u32 {
    let level = 1 + ticks / (LEVEL_SECS * TICKS_PER_SECOND);
    level.min(u64::from(MAX_LEVEL)) as u32
}

/// The pace of the round, an option of the waiting room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pace {
    Calm,
    #[default]
    Normal,
    Frantic,
}

impl Pace {
    pub const ALL: [Pace; 3] = [Pace::Calm, Pace::Normal, Pace::Frantic];
    /// The id of the option.
    pub const OPTION: &'static str = "pace";

    /// The id of its choice.
    pub fn id(self) -> &'static str {
        match self {
            Pace::Calm => "calm",
            Pace::Normal => "normal",
            Pace::Frantic => "frantic",
        }
    }

    /// The pace of the choice `id`, the normal one for any other.
    pub fn of(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|pace| pace.id() == id)
            .unwrap_or_default()
    }

    /// How fast the clocks drain, in percent of the normal pace.
    pub fn percent(self) -> u64 {
        match self {
            Pace::Calm => 80,
            Pace::Normal => 100,
            Pace::Frantic => 125,
        }
    }
}

/// The accessory of the active slot, an option of the waiting room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gear {
    #[default]
    Bellows,
    Dash,
}

impl Gear {
    pub const ALL: [Gear; 2] = [Gear::Bellows, Gear::Dash];
    pub const OPTION: &'static str = "gear";

    pub fn id(self) -> &'static str {
        match self {
            Gear::Bellows => "bellows",
            Gear::Dash => "dash",
        }
    }

    pub fn of(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|gear| gear.id() == id)
            .unwrap_or_default()
    }

    /// The item of the active slot.
    pub fn item(self) -> &'static str {
        match self {
            Gear::Bellows => "gust_bellows",
            Gear::Dash => "dash_bracer",
        }
    }
}

/// The accessories of the body lent to every player, by their names in the content: the wings on
/// the back, then the four passive slots, the Rocket Boots, the Gust Anklet, the crampon soles
/// (the wall-kick of the chimneys) and the grip gloves (the mantle onto an island's edge).
pub const BODY: [&str; 5] = [
    "elytra",
    "rocket_boots",
    "gust_anklet",
    "crampon_soles",
    "grip_gloves",
];

/// What a player is lent, its accessory slots locked: the body and the active accessory.
pub fn loadout(gear: Gear) -> Vec<&'static str> {
    let mut all = BODY.to_vec();
    all.insert(1, gear.item());
    all
}

/// How much a clock drains in a tick at `level` and `pace`, in microseconds.
pub fn drain_us(level: u32, pace: Pace) -> u64 {
    let percent = 100 + DRAIN_STEP_PERCENT * u64::from(level.saturating_sub(1));
    TICK_US * percent * pace.percent() / 10_000
}

/// A player's overload clock: the time left, in microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub left_us: u64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            left_us: START_MS * 1000,
        }
    }
}

impl Clock {
    /// One tick at `level` and `pace`; whether it ran out.
    pub fn tick(&mut self, level: u32, pace: Pace) -> bool {
        self.left_us = self.left_us.saturating_sub(drain_us(level, pace));
        self.left_us == 0
    }

    /// Gives `ms` back, up to `CAP_MS`.
    pub fn extend(&mut self, ms: u64) {
        self.left_us = (self.left_us + ms * 1000).min(CAP_MS * 1000);
    }

    pub fn left_ms(&self) -> u64 {
        self.left_us / 1000
    }

    /// Whether it is in its last seconds.
    pub fn urgent(&self) -> bool {
        self.left_ms() < WARN_MS
    }

    /// `7.4`: the seconds left, to the tenth below.
    pub fn text(&self) -> String {
        let ms = self.left_ms();
        format!("{}.{}", ms / 1000, ms % 1000 / 100)
    }
}

/// The whole second of the last seconds (`WARN_MS`) a clock crossed going from `before` to
/// `after` milliseconds, for a beep: 2 when it went from 2.03 to 1.98, 3 from 3.01 to 2.96.
pub fn beep(before_ms: u64, after_ms: u64) -> Option<u64> {
    let second = before_ms / 1000;
    (after_ms / 1000 < second && second <= WARN_MS / 1000).then_some(second)
}

/// The points of a crystal of `kind` grabbed at `level`, the `chain`-th of a chain (1 out of
/// one): a quarter more at each level, a tenth more per crystal before it on the chain.
pub fn points(kind: Kind, level: u32, chain: u32) -> u64 {
    let level = u64::from(level.max(1));
    let chain = u64::from(chain.clamp(1, CHAIN_MAX_BONUS + 1));
    kind.base_points() * (3 + level) * (9 + chain) / 40
}

/// Why a player is out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Out {
    /// Its clock ran out: the overload blew.
    Overload,
    /// It fell into the void.
    Fell,
    /// It left the round.
    Left,
}

impl Out {
    /// The key of the title it is shown.
    pub fn key(self) -> &'static str {
        match self {
            Out::Overload => "overload.out.overload",
            Out::Fell | Out::Left => "overload.out.fell",
        }
    }
}

/// A player of the round: its clock, its score and chain, what it grabbed, and when and why it
/// went out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runner {
    pub clock: Clock,
    pub score: u64,
    pub chain: u32,
    pub best_chain: u32,
    pub last_grab: Option<u64>,
    pub crystals: u32,
    pub overcharged: u32,
    pub out: Option<(u64, Out)>,
}

impl Runner {
    /// It grabs a crystal of `kind` at tick `now` of the round, at `level`: its clock gets the
    /// crystal's time, its chain goes on or starts again, and it scores. The points.
    pub fn grab(&mut self, kind: Kind, level: u32, now: u64) -> u64 {
        self.clock.extend(kind.bonus_ms());
        let chained = self
            .last_grab
            .is_some_and(|last| now.saturating_sub(last) <= CHAIN_WINDOW_TICKS);
        self.chain = if chained { self.chain + 1 } else { 1 };
        self.best_chain = self.best_chain.max(self.chain);
        self.last_grab = Some(now);
        self.crystals += 1;
        if kind == Kind::Overcharged {
            self.overcharged += 1;
        }
        let points = points(kind, level, self.chain);
        self.score += points;
        points
    }

    /// The chain going on now, at tick `now`: none once its window passed.
    pub fn chain_at(&self, now: u64) -> u32 {
        match self.last_grab {
            Some(last) if now.saturating_sub(last) <= CHAIN_WINDOW_TICKS => self.chain,
            _ => 0,
        }
    }

    pub fn is_out(&self) -> bool {
        self.out.is_some()
    }
}

// ---------------------------------------------------------------------------------------------
// The round

/// Alone, an endless run for the medals; together, the last one in the air wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Solo,
    Versus,
}

impl Mode {
    pub fn of(players: usize) -> Self {
        if players <= 1 {
            Mode::Solo
        } else {
            Mode::Versus
        }
    }
}

/// A round of several ends at the latest after this: the best score of those left wins.
pub const ROUND_CAP_SECS: u64 = 5 * 60;

/// Whether the round is over: alone, once the player is out; together, once one is left or
/// none, or at `ROUND_CAP_SECS`.
pub fn decided(mode: Mode, left: usize, ticks: u64) -> bool {
    match mode {
        Mode::Solo => left == 0,
        Mode::Versus => left <= 1 || ticks >= ROUND_CAP_SECS * TICKS_PER_SECOND,
    }
}

/// The placement of each runner, 1 the first, ties sharing one: those still in by their score,
/// then those out, the last out first, those out at the same tick by their score.
pub fn placements(runners: &[Runner]) -> Vec<u32> {
    // the key a runner ranks by, the greater the better
    let key = |runner: &Runner| {
        let (in_play, out_at) = match runner.out {
            None => (1u8, u64::MAX),
            Some((tick, _)) => (0, tick),
        };
        (in_play, out_at, runner.score)
    };
    runners
        .iter()
        .map(|runner| {
            let mine = key(runner);
            1 + runners.iter().filter(|other| key(other) > mine).count() as u32
        })
        .collect()
}

/// Whether each runner won: together, those placed first; alone, nobody (a run is for the
/// medals and the records).
pub fn winners(mode: Mode, runners: &[Runner]) -> Vec<bool> {
    let placements = placements(runners);
    placements
        .iter()
        .map(|&placement| mode == Mode::Versus && placement == 1)
        .collect()
}

/// The medals of a run alone, by the points it scored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Medal {
    Bronze,
    Silver,
    Gold,
    Ember,
}

impl Medal {
    pub const ALL: [Medal; 4] = [Medal::Bronze, Medal::Silver, Medal::Gold, Medal::Ember];

    /// The points a run needs for it.
    pub fn points(self) -> u64 {
        match self {
            Medal::Bronze => 1_500,
            Medal::Silver => 4_000,
            Medal::Gold => 8_000,
            Medal::Ember => 15_000,
        }
    }

    /// The key of the word of the results of a run that earned it.
    pub fn results_key(self) -> &'static str {
        match self {
            Medal::Bronze => "overload.results.bronze",
            Medal::Silver => "overload.results.silver",
            Medal::Gold => "overload.results.gold",
            Medal::Ember => "overload.results.ember",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Medal::Bronze => "overload.medal.bronze",
            Medal::Silver => "overload.medal.silver",
            Medal::Gold => "overload.medal.gold",
            Medal::Ember => "overload.medal.ember",
        }
    }
}

/// The best medal `score` earns.
pub fn medal(score: u64) -> Option<Medal> {
    Medal::ALL
        .into_iter()
        .rev()
        .find(|medal| score >= medal.points())
}

/// The next medal `score` has not earned yet.
pub fn next_medal(score: u64) -> Option<Medal> {
    Medal::ALL.into_iter().find(|medal| score < medal.points())
}

// ---------------------------------------------------------------------------------------------
// What the players read

/// A line of the language files with its arguments, as the clients translate it
/// (`client::lang_line`).
pub fn lang(key: &str, args: &[&str]) -> String {
    let mut line = format!("\u{1F}{key}");
    for arg in args {
        line.push('\u{1F}');
        line.push_str(arg);
    }
    line
}

/// The colour of a clock, as a tag of the markup: frost with time, gold getting short, red in
/// its last seconds, pulsing with white every quarter of a second (`tick` of the round).
pub fn clock_tint(clock: &Clock, tick: u64) -> &'static str {
    let ms = clock.left_ms();
    if ms >= 2 * WARN_MS {
        "frost"
    } else if ms >= WARN_MS {
        "gold"
    } else if (tick / 5).is_multiple_of(2) {
        "red"
    } else {
        "white"
    }
}

/// The clock in its colour: `{red}2.4{/}`.
pub fn clock_markup(clock: &Clock, tick: u64) -> String {
    format!("{{{}}}{}{{/}}", clock_tint(clock, tick), clock.text())
}

/// The seconds of `ticks` as `m:ss`.
pub fn minutes(ticks: u64) -> String {
    let seconds = ticks / TICKS_PER_SECOND;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The drain of `level` at `pace` against the first level's at the normal pace, as `×1.4`.
pub fn drain_factor(level: u32, pace: Pace) -> String {
    let tenths = (drain_us(level, pace) * 10 + TICK_US / 2) / TICK_US;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// A runner as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub runner: Runner,
}

/// The side panel: the level and the drain, the time of the round or who is left, then the
/// runners by rank with their clock and points, and the viewer's own line (`viewer`, `None` for a
/// spectator): its chain, and alone the next medal.
pub fn sidebar(
    mode: Mode,
    level: u32,
    pace: Pace,
    ticks: u64,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![lang(
        "overload.sidebar.level",
        &[&level.to_string(), &drain_factor(level, pace)],
    )];
    let left = rows.iter().filter(|row| !row.runner.is_out()).count();
    lines.push(match mode {
        Mode::Solo => lang("overload.sidebar.time", &[&minutes(ticks)]),
        Mode::Versus => lang(
            "overload.sidebar.left",
            &[&left.to_string(), &rows.len().to_string()],
        ),
    });
    lines.push(String::new());
    let runners: Vec<Runner> = rows.iter().map(|row| row.runner.clone()).collect();
    let placements = placements(&runners);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&index| (placements[index], index));
    for index in order {
        let row = &rows[index];
        let clock = if row.runner.is_out() {
            "-".to_string()
        } else {
            row.runner.clock.text()
        };
        lines.push(lang(
            "overload.sidebar.row",
            &[&row.name, &clock, &row.runner.score.to_string()],
        ));
    }
    if let Some(viewer) = viewer.and_then(|index| rows.get(index)) {
        lines.push(String::new());
        lines.push(lang(
            "overload.sidebar.you",
            &[
                &viewer.runner.score.to_string(),
                &viewer.runner.chain_at(ticks).to_string(),
            ],
        ));
        if mode == Mode::Solo {
            lines.push(match next_medal(viewer.runner.score) {
                Some(next) => lang(
                    "overload.sidebar.next_medal",
                    &[next.key(), &next.points().to_string()],
                ),
                None => lang("overload.sidebar.all_medals", &[]),
            });
        }
    }
    lines
}
