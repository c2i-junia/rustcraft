//! The map of Le Brasier, the hub of the official network, shared by the lobby's two mods: an
//! archipelago of basalt islands floating over a sea of clouds at the blue hour. The Grand Foyer,
//! the island at the centre, holds the spawn, the giant forge whose flame grows with the rounds
//! of the week, the host of Game Night and the board of the daily challenges; a ring of twelve
//! islets (`ISLETS`), one per mode, each at the end of a pier (Les Quais), holds the mode's
//! portal, its host and a beacon of its colour, and a jump pad to the next islet. Around the
//! Foyer stand the Hall of Records, the Workshop, the Fisher's Pontoon and the Trial Forge,
//! built and waiting for their content, and along its cliffs runs La Voie du Vertige, a secret
//! parkour with twelve embers to find (`embers`). `worldgen` lays it into the chunks (`Column`),
//! `gameplay` tests the players against its zones: both read the same constants, so the zones
//! are where the frames stand.
//!
//! The Foyer's top is at `SURFACE_Y`, the height of the block a new player of a void world
//! stands on (`server::world::generation::VOID_SPAWN_HEIGHT`). Pure, with no dependency: tested
//! natively.

use std::sync::OnceLock;

/// The height of the top of the islands, their piers and their plazas.
pub const SURFACE_Y: i32 = 64;
/// Where the players appear and respawn: their feet, on the gold block south of the forge.
pub const SPAWN: [f32; 3] = [0.5, (SURFACE_Y + 1) as f32, 10.5];
/// The way the players face at the spawn, in degrees as `players.teleport-facing` takes it:
/// north, to the forge and the islets beyond.
pub const SPAWN_YAW: f32 = 0.0;
/// The top and the underside of the sea of clouds under the islands (the worldgen's veil).
pub const VEIL_TOP: i32 = 38;
pub const VEIL_BOTTOM: i32 = 26;
/// Feet under this height fell into the clouds: they go back to `SPAWN`.
pub const FALL_Y: f32 = 34.0;
/// The time of day of the hub, in ticks from sunset: the blue hour, the sun some 17 degrees
/// under the horizon, the last warmth gone from the sky but not yet the night's black
/// (`world.set-time-of-day`).
pub const BLUE_HOUR: u32 = 1150;

/// The radius of the Grand Foyer, before the waves of its edge.
const FOYER: f32 = 29.0;
/// The radius of the plaza around the forge, and of its ring.
const PLAZA: f32 = 11.5;
const PLAZA_RING: f32 = 12.5;
/// The radius of the basin of the forge, and of its rim.
const BASIN: f32 = 3.5;
const BASIN_RIM: f32 = 4.6;
/// How deep the cliffs of the Foyer go under its edge, and the cone under them at its centre.
const CLIFF: i32 = 9;
const CONE: f32 = 22.0;
/// The distance of the islets from the centre, and their radius before their waves.
pub const RING: f32 = 62.0;
const ISLET: f32 = 9.0;
/// How far along its way from the islet's centre the frame of its portal stands.
const FRAME_ALONG: i32 = 3;
/// How far a pier's lantern posts are from each other, along the pier.
const POST_STEP: i32 = 6;
/// The heights of the beacons' tubes of glass.
const BEACON: i32 = 9;
/// The box of the whole map, from the centre, on x and z.
const REACH: i32 = 76;

/// The sixteen dyes, in the order the content names their blocks (`<colour>_wool`,
/// `<colour>_lantern`, `<colour>_stained_glass`): a colour of the map is an index of it.
pub const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
const WHITE: u8 = 0;
const ORANGE: u8 = 1;
const MAGENTA: u8 = 2;
const LIGHT_BLUE: u8 = 3;
const YELLOW: u8 = 4;
const LIME: u8 = 5;
const PINK: u8 = 6;
const GRAY: u8 = 7;
const CYAN: u8 = 9;
const PURPLE: u8 = 10;
const BLUE: u8 = 11;
const BROWN: u8 = 12;
const GREEN: u8 = 13;
const RED: u8 = 14;

/// The side of the archipelago an island is on, which its ground shows: Braise (the embers,
/// north and west), Givre (the frost, south and east) or the amethyst of the later modes
/// (north-east).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Braise,
    Givre,
    Amethyst,
}

/// An islet of the ring: the mode its portal queues for, or will once it exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Islet {
    /// The game's id in the hub's catalogue (`network.toml`), which `/play` takes too.
    pub game: &'static str,
    /// Its English name, as the catalogue's.
    pub name: &'static str,
    /// The colour of its frame, its beacon and its lanterns, an index of `COLOURS`.
    pub colour: u8,
    /// Whether the mode is on the network: a closed islet's frame is grey and dark, and its
    /// portal queues for nothing.
    pub open: bool,
    /// The kind of mob of its host, who shows the card of the mode.
    pub host: Option<&'static str>,
    pub side: Side,
}

const fn open(game: &'static str, name: &'static str, colour: u8, host: &'static str) -> Islet {
    Islet {
        game,
        name,
        colour,
        open: true,
        host: Some(host),
        side: Side::Braise,
    }
}

/// The islets, by their slot on the ring: the first north, then every 30 degrees towards the
/// west, the south and the east. The modes on the network are on the side of Braise, The Pass,
/// The Cage, Rail Rush and Trapline on that of Givre, and The Descent and The Hearths on the
/// Amethyst side.
pub const ISLETS: [Islet; 12] = [
    open("replica", "Replica", YELLOW, "mason"),
    open("floor", "Collapse", LIGHT_BLUE, "farmer"),
    open("course", "The Maze", LIME, "cartographer"),
    open("wall", "The Wall", ORANGE, "shepherd"),
    open("front", "The Front", CYAN, "fisher"),
    open("firebrand", "Firebrand", MAGENTA, "smith"),
    Islet {
        side: Side::Givre,
        ..open("pass", "The Pass", PINK, "mason")
    },
    Islet {
        side: Side::Givre,
        ..open("arena", "The Cage", RED, "healer")
    },
    Islet {
        side: Side::Givre,
        ..open("rail", "Rail Rush", BROWN, "smith")
    },
    Islet {
        side: Side::Givre,
        ..open("trapline", "Trapline", GREEN, "librarian")
    },
    Islet {
        side: Side::Amethyst,
        ..open("descent", "The Descent", PURPLE, "cartographer")
    },
    Islet {
        side: Side::Amethyst,
        ..open("hearths", "The Hearths", BLUE, "smith")
    },
];

/// The islet of `game` whose portal is open, if the hub has one.
pub fn portal(game: &str) -> Option<&'static Islet> {
    ISLETS.iter().find(|islet| islet.open && islet.game == game)
}

/// The angle of the slot `slot` of the ring, in radians, from +x towards +z.
fn slot_angle(slot: usize) -> f32 {
    (270.0 - 30.0 * slot as f32).to_radians()
}

/// The way from the centre towards the angle `angle`, as a unit step on x or z: the axis the
/// frames of an islet there face.
fn cardinal(angle: f32) -> (i32, i32) {
    let (sin, cos) = angle.sin_cos();
    if cos.abs() > sin.abs() {
        (cos.signum() as i32, 0)
    } else {
        (0, sin.signum() as i32)
    }
}

impl Islet {
    /// Its slot on the ring.
    pub fn slot(&self) -> usize {
        ISLETS.iter().position(|islet| islet == self).unwrap_or(0)
    }

    fn angle(&self) -> f32 {
        slot_angle(self.slot())
    }

    /// The cell at the centre of the islet.
    pub fn centre(&self) -> (i32, i32) {
        let angle = self.angle();
        (
            (RING * angle.cos()).round() as i32,
            (RING * angle.sin()).round() as i32,
        )
    }

    /// The unit step on x or z of its way: from the pier through the frame, away from the Foyer.
    pub fn dir(&self) -> (i32, i32) {
        cardinal(self.angle())
    }

    /// The coordinates of the cell `(x, z)` in the frame of this islet: how far it is from its
    /// centre along its way, and how far across (positive to the right).
    pub fn local(&self, x: i32, z: i32) -> (i32, i32) {
        let ((cx, cz), (dx, dz)) = (self.centre(), self.dir());
        let (rx, rz) = (x - cx, z - cz);
        (rx * dx + rz * dz, -rx * dz + rz * dx)
    }

    /// The cell `along` the islet's way and `across` it from its centre, in the world.
    pub fn world(&self, along: i32, across: i32) -> (i32, i32) {
        let ((cx, cz), (dx, dz)) = (self.centre(), self.dir());
        (cx + dx * along - dz * across, cz + dz * along + dx * across)
    }

    /// The next islet of the ring, which its jump pad sends to.
    pub fn next(&self) -> &'static Islet {
        &ISLETS[(self.slot() + 1) % ISLETS.len()]
    }

    /// The side, 1 to the right or -1 to the left, of the next islet: its jump pad is there,
    /// and its host on the other side.
    fn pad_side(&self) -> i32 {
        let (x, z) = self.next().centre();
        if self.local(x, z).1 >= 0 {
            1
        } else {
            -1
        }
    }

    /// The cell at the centre of the frame's sill, the middle of its opening's bottom row.
    pub fn sill(&self) -> [i32; 3] {
        let (x, z) = self.world(FRAME_ALONG, 0);
        [x, SURFACE_Y, z]
    }

    /// Whether the cell `(x, y, z)` is in the zone of this islet's portal, an open one: the
    /// opening of its frame, and the cells just before and after it, from the floor up.
    pub fn zone_holds(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        self.open
            && (FRAME_ALONG - 1..=FRAME_ALONG + 1).contains(&along)
            && across.abs() <= 1
            && (SURFACE_Y + 1..=SURFACE_Y + 4).contains(&y)
    }

    /// Whether the cell `(x, y, z)` is near enough the frame for the name of its mode to be
    /// shown.
    pub fn near(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (FRAME_ALONG - 7..=FRAME_ALONG + 2).contains(&along)
            && across.abs() <= 5
            && (SURFACE_Y - 2..=SURFACE_Y + 8).contains(&y)
    }

    /// The cell at the centre of its jump pad, on the islet's top.
    pub fn pad(&self) -> [i32; 3] {
        let (x, z) = self.world(0, 4 * self.pad_side());
        [x, SURFACE_Y, z]
    }

    /// Where a player launched from the previous islet's pad lands: on this islet's path,
    /// before its frame and on the side the jump comes from.
    pub fn landing(&self) -> [i32; 3] {
        let (x, z) = self.world(-4, -self.pad_side());
        [x, SURFACE_Y, z]
    }

    /// Where the feet of its host stand, if it has one: on the side away from the pad.
    pub fn host_feet(&self) -> Option<[f32; 3]> {
        self.host?;
        let (x, z) = self.world(0, -5 * self.pad_side());
        Some([x as f32 + 0.5, (SURFACE_Y + 1) as f32, z as f32 + 0.5])
    }
}

/// The cell of feet at `feet`, a position in blocks.
fn cell_of(feet: [f32; 3]) -> (i32, i32, i32) {
    (
        feet[0].floor() as i32,
        feet[1].floor() as i32,
        feet[2].floor() as i32,
    )
}

/// The islet whose open portal's zone holds feet at `feet`, if any.
pub fn portal_at(feet: [f32; 3]) -> Option<&'static Islet> {
    let (x, y, z) = cell_of(feet);
    ISLETS.iter().find(|islet| islet.zone_holds(x, y, z))
}

/// The islet whose frame feet at `feet` are near, if any, open or not.
pub fn islet_near(feet: [f32; 3]) -> Option<&'static Islet> {
    let (x, y, z) = cell_of(feet);
    ISLETS.iter().find(|islet| islet.near(x, y, z))
}

/// The islet whose jump pad feet at `feet` stand on, if any.
pub fn pad_at(feet: [f32; 3]) -> Option<&'static Islet> {
    let (x, y, z) = cell_of(feet);
    if y != SURFACE_Y + 1 || feet[1] - y as f32 > 0.25 {
        return None;
    }
    ISLETS.iter().find(|islet| {
        let [px, _, pz] = islet.pad();
        (x - px).abs() <= 1 && (z - pz).abs() <= 1
    })
}

/// Whether feet at `feet` fell off the islands.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// How strongly gravity pulls a player down, and how high a launch rises over the higher of
/// its ends, in blocks.
const GRAVITY: f32 = 30.0;
const LAUNCH_APEX: f32 = 7.0;

/// The velocity, in blocks per second, that carries feet at `from` to `to` through the air
/// under the engine's gravity (`shared::players::GRAVITY`), with no drag: the launch of a jump
/// pad (`players.launch`). The flight rises `LAUNCH_APEX` over the higher end.
pub fn launch_velocity(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    let apex = from[1].max(to[1]) + LAUNCH_APEX;
    let up = (2.0 * GRAVITY * (apex - from[1])).sqrt();
    let down = (2.0 * GRAVITY * (apex - to[1])).sqrt();
    let flight = (up + down) / GRAVITY;
    [(to[0] - from[0]) / flight, up, (to[2] - from[2]) / flight]
}

/// The velocity that a player on the pad of `islet` is launched at, to the next islet.
pub fn pad_launch(islet: &Islet) -> [f32; 3] {
    let feet = |[x, y, z]: [i32; 3]| [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
    launch_velocity(feet(islet.pad()), feet(islet.next().landing()))
}

/// A place of the Foyer that waits for its content, or holds one: its name is shown to the
/// players near it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The board of the daily challenges.
    Board,
    /// The stand of the host of Game Night.
    Night,
    HallOfRecords,
    Workshop,
    FishersPontoon,
    TrialForge,
}

impl Place {
    pub const ALL: [Place; 6] = [
        Place::Board,
        Place::Night,
        Place::HallOfRecords,
        Place::Workshop,
        Place::FishersPontoon,
        Place::TrialForge,
    ];

    /// The key of the line shown near it, in `data/lang/*.ron`.
    pub fn key(self) -> &'static str {
        match self {
            Place::Board => "lobby.place.board",
            Place::Night => "lobby.place.night",
            Place::HallOfRecords => "lobby.place.hall",
            Place::Workshop => "lobby.place.workshop",
            Place::FishersPontoon => "lobby.place.fishing",
            Place::TrialForge => "lobby.place.trial",
        }
    }

    /// The cell at its centre, and how far from it on x and z it is near.
    fn centre(self) -> ((i32, i32), i32) {
        match self {
            Place::Board => ((8, 5), 3),
            Place::Night => (
                (NIGHT_HOST[0].floor() as i32, NIGHT_HOST[2].floor() as i32),
                2,
            ),
            Place::HallOfRecords => (HALL, 6),
            Place::Workshop => (WORKSHOP, 5),
            Place::FishersPontoon => (fisher_end(), 4),
            Place::TrialForge => (TRIAL, 5),
        }
    }
}

/// The place feet at `feet` are near, if any.
pub fn place_near(feet: [f32; 3]) -> Option<Place> {
    let (x, y, z) = cell_of(feet);
    if !(SURFACE_Y - 1..=SURFACE_Y + 6).contains(&y) {
        return None;
    }
    Place::ALL.into_iter().find(|place| {
        let ((cx, cz), reach) = place.centre();
        (x - cx).abs() <= reach && (z - cz).abs() <= reach
    })
}

/// Where the feet of the host of Game Night stand, west of the spawn by the forge.
pub const NIGHT_HOST: [f32; 3] = [-4.5, (SURFACE_Y + 1) as f32, 5.5];
/// The kind of mob of the host of Game Night.
pub const NIGHT_HOST_KIND: &str = "librarian";
/// Where the feet of the Artisan stand, the host of the Workshop: behind its counter, beside the
/// mannequin.
pub const WORKSHOP_HOST: [f32; 3] = [
    (WORKSHOP.0 - 2) as f32 + 0.5,
    (SURFACE_Y + 1) as f32,
    (WORKSHOP.1 + 1) as f32 + 0.5,
];
/// The kind of mob of the Artisan.
pub const WORKSHOP_HOST_KIND: &str = "shepherd";
/// Where the feet of the Archivist stand, the host of the Hall of Records, who opens the Carnet
/// des rivalités: at the east end of the aisle, facing the spawn.
pub const HALL_HOST: [f32; 3] = [
    (HALL.0 + 3) as f32 + 0.5,
    (SURFACE_Y + 1) as f32,
    HALL.1 as f32 + 0.5,
];
/// The kind of mob of the Archivist.
pub const HALL_HOST_KIND: &str = "librarian";

/// What a plinth of the Hall of Records shows: the record of a game, or the last crowned of a
/// Game Night.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallSlot {
    Record(&'static str),
    Crown,
}

/// The games of the plinths of the Hall, in two rows of six facing the aisle: the back row
/// (north) first, from the west.
pub const HALL_GAMES: [&str; 12] = [
    "floor",
    "course",
    "arena",
    "replica",
    "wall",
    "firebrand",
    "front",
    "pass",
    "rail",
    "trapline",
    "descent",
    "hearths",
];

/// The plinths of the Hall: where the feet of each statue stand, the way it looks (in degrees,
/// 0 toward -z, 90 toward -x, 180 toward +z), and what it shows. The records stand on the rows
/// `z = ±2` of the Hall, the crowned at the west end of the aisle.
pub fn hall_plinths() -> Vec<([f32; 3], f32, HallSlot)> {
    let feet = |x: i32, z: i32| {
        [
            (HALL.0 + x) as f32 + 0.5,
            (SURFACE_Y + 2) as f32,
            (HALL.1 + z) as f32 + 0.5,
        ]
    };
    let mut plinths: Vec<_> = HALL_GAMES
        .iter()
        .enumerate()
        .map(|(i, game)| {
            let x = HALL_PLINTH_XS[i % HALL_PLINTH_XS.len()];
            // the back row looks south to the aisle, the front row north
            let (z, yaw) = if i < HALL_PLINTH_XS.len() {
                (-2, 180.0)
            } else {
                (2, 0.0)
            };
            (feet(x, z), yaw, HallSlot::Record(game))
        })
        .collect();
    // the crowned looks east, down the aisle
    plinths.push((feet(HALL_CROWN, 0), 270.0, HallSlot::Crown));
    plinths
}

/// The columns of the plinths of the records, from the Hall's centre.
const HALL_PLINTH_XS: [i32; 6] = [-5, -3, -1, 1, 3, 5];
/// The column of the plinth of the crowned, on the aisle (`z = 0`).
const HALL_CROWN: i32 = -5;

/// The centres of the Hall of Records (north-west), of the Workshop (east) and of the Trial
/// Forge (north-east), on the Foyer.
const HALL: (i32, i32) = (-13, -11);
const WORKSHOP: (i32, i32) = (19, 5);
const TRIAL: (i32, i32) = (15, -15);
/// The angle of the Fisher's Pontoon, between the piers of The Cage and The Pass, and how far its
/// platform is from the centre.
const FISHER_ANGLE: f32 = 75.0;
const FISHER_END: f32 = 40.0;
/// The angles of the channels of embers that cross the Foyer to its cliffs.
const CHANNELS: [f32; 3] = [45.0, 165.0, 285.0];
/// The beacons of Braise and Givre either side of the forge, and their colours.
const FOYER_BEACONS: [((i32, i32), u8); 2] = [((-9, -3), ORANGE), ((9, -3), LIGHT_BLUE)];

fn fisher_end() -> (i32, i32) {
    let angle = FISHER_ANGLE.to_radians();
    (
        (FISHER_END * angle.cos()).round() as i32,
        (FISHER_END * angle.sin()).round() as i32,
    )
}

/// The stages of the forge's flame: the rounds of the week from which each shows, its height and
/// its width at the base.
pub const FLAME_STAGES: [u32; 5] = [0, 1, 10, 30, 80];
const FLAME_HEIGHT: [i32; 5] = [4, 6, 9, 12, 15];
const FLAME_WIDTH: [f32; 5] = [1.7, 2.1, 2.5, 2.9, 3.3];

/// The stage of the flame for `rounds` rounds played this week.
pub fn flame_stage(rounds: u32) -> usize {
    FLAME_STAGES
        .iter()
        .rposition(|&from| rounds >= from)
        .unwrap_or(0)
}

/// The cells the flame of any stage may take, over the basin: what a change of stage lays
/// again, each with what the new stage puts there (`Cell::Keep` for air).
pub fn flame_cells(stage: usize) -> Vec<([i32; 3], Cell)> {
    let top = SURFACE_Y + FLAME_HEIGHT[FLAME_HEIGHT.len() - 1];
    let mut cells = Vec::new();
    for x in -4..4 {
        for z in -4..4 {
            if !in_basin(x, z) {
                continue;
            }
            for y in SURFACE_Y + 1..=top {
                cells.push(([x, y, z], flame(stage, x, y, z).unwrap_or(Cell::Keep)));
            }
        }
    }
    cells
}

/// Whether the column `(x, z)` is in the basin of the forge.
fn in_basin(x: i32, z: i32) -> bool {
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    fx * fx + fz * fz <= BASIN * BASIN
}

/// Whether the cell `(x, h, z)`, `h` over the basin's floor, is in the flame of `stage`.
fn in_flame(stage: usize, x: i32, h: i32, z: i32) -> bool {
    let height = FLAME_HEIGHT[stage];
    if h < 0 || h >= height {
        return false;
    }
    let t = h as f32 / height as f32;
    // a tongue licks higher here and there, by the hash of the column
    let flicker = if t > 0.4 {
        (hash(x, z, 31 + stage as u32) % 3) as f32 * 0.25 - 0.2
    } else {
        0.0
    };
    let radius = (FLAME_WIDTH[stage] * (1.0 - t).powf(0.6) + flicker).min(BASIN - 0.3);
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    (fx * fx + fz * fz).sqrt() <= radius
}

/// What the flame of `stage` puts at `(x, y, z)`, if anything: lava inside, closed in on every
/// side, under a shell of orange glass turning yellow towards its top.
pub fn flame(stage: usize, x: i32, y: i32, z: i32) -> Option<Cell> {
    let stage = stage.min(FLAME_HEIGHT.len() - 1);
    let h = y - SURFACE_Y - 1;
    if !in_flame(stage, x, h, z) {
        return None;
    }
    let inside = |dx: i32, dh: i32, dz: i32| {
        // the basin's floor of glass closes the flame from under
        (h + dh < 0) || in_flame(stage, x + dx, h + dh, z + dz)
    };
    let closed = inside(1, 0, 0)
        && inside(-1, 0, 0)
        && inside(0, 0, 1)
        && inside(0, 0, -1)
        && inside(0, 1, 0)
        && inside(0, -1, 0);
    Some(if closed {
        Cell::Lava
    } else if (h as f32) < FLAME_HEIGHT[stage] as f32 * 0.55 {
        Cell::EmberGlass
    } else {
        Cell::FlameGlass
    })
}

/// The box of cells the map fills, both corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-REACH, VEIL_BOTTOM, -REACH],
        [REACH, SURFACE_Y + 16, REACH],
    )
}

/// What a cell of the map holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Left as the engine made it: the void's air.
    Keep,
    Basalt,
    PolishedBasalt,
    Gloomrock,
    PolishedGloomrock,
    ChiseledGloomrock,
    CobbledGloomrock,
    Obsidian,
    Magma,
    /// Orange glass over the embers, and yellow glass at the top of the flame.
    EmberGlass,
    FlameGlass,
    Lava,
    Snow,
    Ice,
    Glowcrystal,
    Planks,
    Log,
    Fence,
    Barrel,
    Campfire,
    /// A lantern of no colour.
    Lantern,
    /// The block the players appear on, and the centre of a jump pad.
    Gold,
    /// A block of a colour of `COLOURS`, by its index.
    Wool(u8),
    ColouredLantern(u8),
    StainedGlass(u8),
}

/// A hash of a cell, for the crags, the patches of the ground and the flicker of the flame.
fn hash(x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// The radius of the Foyer's edge towards the angle `angle`: a circle with a few soft waves.
fn foyer_edge(angle: f32) -> f32 {
    FOYER + 1.3 * (3.0 * angle + 0.7).sin() + 0.9 * (5.0 * angle + 1.9).cos()
}

/// The radius of the edge of the islet of slot `slot` towards `angle`, from its centre.
fn islet_edge(slot: usize, angle: f32) -> f32 {
    let phase = slot as f32;
    ISLET + 0.8 * (3.0 * angle + phase).sin() + 0.5 * (5.0 * angle + 2.0 * phase).cos()
}

/// The side of the Foyer at the angle `angle`, in degrees from +x towards +z.
fn side_at(degrees: f32) -> Side {
    let degrees = degrees.rem_euclid(360.0);
    if (290.0..345.0).contains(&degrees) {
        Side::Amethyst
    } else if degrees >= 345.0 || degrees < 110.0 {
        Side::Givre
    } else {
        Side::Braise
    }
}

/// The ground at the top of an island at `(x, z)` on `side`.
fn ground(side: Side, x: i32, z: i32) -> Cell {
    let roll = hash(x, z, 3) % 20;
    match side {
        Side::Braise => match roll {
            0..=3 => Cell::CobbledGloomrock,
            4 => Cell::Obsidian,
            _ => Cell::Basalt,
        },
        Side::Givre => match roll {
            0..=9 => Cell::Snow,
            10..=12 => Cell::Ice,
            13..=15 => Cell::Gloomrock,
            _ => Cell::Basalt,
        },
        Side::Amethyst => match roll {
            0 => Cell::Glowcrystal,
            1..=5 => Cell::PolishedGloomrock,
            _ => Cell::Gloomrock,
        },
    }
}

/// What the underside of an island on `side` is at its lowest cells, where the embers, the
/// frost or the crystals show.
fn underside_tip(side: Side, x: i32, y: i32, z: i32) -> Cell {
    let roll = hash(x, z, y as u32) % 6;
    match (side, roll) {
        (Side::Braise, 0) => Cell::Magma,
        (Side::Givre, 0 | 1) => Cell::Ice,
        (Side::Amethyst, 0) => Cell::Glowcrystal,
        _ => Cell::Gloomrock,
    }
}

/// The distance of `(x, z)` from the segment of the ray at `angle` between `from` and `to`
/// from the centre: how far along it, and how far across (positive towards greater angles).
fn ray(angle: f32, x: i32, z: i32) -> (f32, f32) {
    let (sin, cos) = angle.sin_cos();
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    (fx * cos + fz * sin, -fx * sin + fz * cos)
}

/// A ledge of La Voie du Vertige: the cells of its top, at `y`, and whether an ember lies on
/// it, on its outer cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ledge {
    pub cells: Vec<(i32, i32)>,
    pub y: i32,
    pub ember: Option<(i32, i32)>,
}

/// The angles La Voie du Vertige runs between, in degrees, from its start north-west by the
/// pier of Replica, round the west, to its end south by the pier of The Pass.
const VOIE_FROM: f32 = 262.0;
const VOIE_TO: f32 = 99.0;
/// The height of its lowest ledges.
const VOIE_LOW: i32 = SURFACE_Y - 10;
/// The embers to find along it.
pub const EMBERS: usize = 12;

/// The ledges of La Voie du Vertige, in the order it is run: platforms of one to three cells
/// along the cliffs, a cell or two apart, going down from under the Foyer's edge to dip under
/// the piers and back up to it, twelve of them with an ember.
pub fn voie() -> &'static [Ledge] {
    static LEDGES: OnceLock<Vec<Ledge>> = OnceLock::new();
    LEDGES.get_or_init(lay_voie)
}

fn lay_voie() -> Vec<Ledge> {
    // the cells of its way, two abreast: the inner by the cliff, the outer over the void
    let mut path: Vec<((i32, i32), (i32, i32))> = Vec::new();
    let steps = ((VOIE_FROM - VOIE_TO) * 20.0) as usize;
    for step in 0..=steps {
        let degrees = VOIE_FROM - step as f32 * 0.05;
        let angle = degrees.to_radians();
        let edge = foyer_edge(angle);
        let at = |r: f32| {
            (
                (r * angle.cos()).floor() as i32,
                (r * angle.sin()).floor() as i32,
            )
        };
        let (inner, outer) = (at(edge + 1.6), at(edge + 2.6));
        if path.last().is_none_or(|&(last, _)| last != inner) {
            path.push((inner, outer));
        }
    }
    let total = path.len();
    let mut ledges = Vec::new();
    let (mut index, mut seed) = (0, 0u32);
    while index < total {
        seed += 1;
        let length = [1, 2, 2, 3][(hash(seed as i32, 7, 11) % 4) as usize];
        let end = (index + length).min(total);
        let cells: Vec<(i32, i32)> = path[index..end]
            .iter()
            .flat_map(|&(inner, outer)| [inner, outer])
            .collect();
        ledges.push(Ledge {
            cells,
            y: 0,
            ember: None,
        });
        // a gap of one cell, sometimes two in the first half, where the way goes down
        let wide = index < total / 2 && hash(seed as i32, 5, 13).is_multiple_of(3);
        index = end + if wide { 2 } else { 1 };
    }
    // down a block a ledge from under the edge, low along the cliffs and under the piers,
    // and up a block a ledge to a step under the edge at the end
    let count = ledges.len();
    for (at, ledge) in ledges.iter_mut().enumerate() {
        let down = SURFACE_Y - 2 - at as i32;
        let up = SURFACE_Y - 1 - (count - 1 - at) as i32;
        ledge.y = down.max(up).max(VOIE_LOW);
    }
    let count = ledges.len();
    for ember in 0..EMBERS {
        let at = 2 + ember * (count - 5) / (EMBERS - 1);
        let ledge = &mut ledges[at];
        ledge.ember = ledge.cells.get(1).copied();
    }
    ledges
}

/// The cells of the embers of La Voie du Vertige, where their lanterns stand, by number.
pub fn embers() -> Vec<[i32; 3]> {
    voie()
        .iter()
        .filter_map(|ledge| ledge.ember.map(|(x, z)| [x, ledge.y + 1, z]))
        .collect()
}

/// The ember feet at `feet` are close enough to take, by number, if any.
pub fn ember_at(feet: [f32; 3]) -> Option<usize> {
    embers().iter().position(|&[x, y, z]| {
        let (dx, dy, dz) = (
            feet[0] - (x as f32 + 0.5),
            feet[1] - y as f32,
            feet[2] - (z as f32 + 0.5),
        );
        dx * dx + dz * dz <= 1.7 * 1.7 && (-1.0..=1.5).contains(&dy)
    })
}

/// What lies in the column `(x, z)`, worked out once for all its cells.
pub struct Column {
    x: i32,
    z: i32,
    /// The distance from the centre, and the angle from +x towards +z in degrees from 0 to 360.
    distance: f32,
    degrees: f32,
    /// The Foyer's edge towards the column.
    edge: f32,
    /// The islet of the column's angle on the ring, and the column's distance from its centre.
    islet: &'static Islet,
    from_islet: f32,
    /// The ledges of La Voie du Vertige in the column, by their height.
    ledges: Vec<(i32, bool)>,
}

impl Column {
    /// The column `(x, z)`.
    pub fn at(x: i32, z: i32) -> Self {
        let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
        let distance = (fx * fx + fz * fz).sqrt();
        let angle = fz.atan2(fx);
        let degrees = angle.to_degrees().rem_euclid(360.0);
        let slot = ((270.0 - degrees) / 30.0).round().rem_euclid(12.0) as usize;
        let islet = &ISLETS[slot % ISLETS.len()];
        let (cx, cz) = islet.centre();
        let from_islet = ((fx - cx as f32 - 0.5).powi(2) + (fz - cz as f32 - 0.5).powi(2)).sqrt();
        let edge = foyer_edge(angle);
        let ledges = if (edge..edge + 4.0).contains(&distance) {
            voie()
                .iter()
                .filter_map(|ledge| {
                    let on = ledge.cells.contains(&(x, z));
                    on.then_some((ledge.y, ledge.ember == Some((x, z))))
                })
                .collect()
        } else {
            Vec::new()
        };
        Column {
            x,
            z,
            distance,
            degrees,
            edge,
            islet,
            from_islet,
            ledges,
        }
    }

    /// What the map puts at the height `y` of the column.
    pub fn cell(&self, y: i32) -> Cell {
        if let Some(cell) = self.voie_cell(y) {
            return cell;
        }
        if self.distance <= self.edge + 1.0 {
            return self.foyer_cell(y);
        }
        if self.from_islet <= ISLET + 2.0 {
            return self.islet_cell(y);
        }
        if let Some(cell) = self.pier_cell(y) {
            return cell;
        }
        if let Some(cell) = self.fisher_cell(y) {
            return cell;
        }
        Cell::Keep
    }

    fn voie_cell(&self, y: i32) -> Option<Cell> {
        self.ledges.iter().find_map(|&(top, ember)| {
            if y == top {
                Some(Cell::Basalt)
            } else if y == top - 1 {
                Some(Cell::PolishedBasalt)
            } else if ember && y == top + 1 {
                Some(Cell::ColouredLantern(ORANGE))
            } else {
                None
            }
        })
    }

    /// The Grand Foyer.
    fn foyer_cell(&self, y: i32) -> Cell {
        let (x, z) = (self.x, self.z);
        if let Some(cell) = self.foyer_building(y) {
            return cell;
        }
        if self.distance > self.edge {
            return self.pier_cell(y).unwrap_or(Cell::Keep);
        }
        let rim = self.edge - self.distance;
        // the cliffs, columns with jagged feet, and the cone under the centre
        let bottom = if rim < 3.0 {
            SURFACE_Y - CLIFF - (hash(x, z, 1) % 4) as i32
        } else {
            let depth = (rim - 3.0) / (self.edge - 3.0);
            SURFACE_Y - CLIFF - 3 - (CONE * depth.powf(0.9)) as i32 - (hash(x, z, 2) % 3) as i32
        };
        if y > SURFACE_Y || y < bottom {
            return Cell::Keep;
        }
        let channel = CHANNELS.iter().any(|&degrees| {
            let (along, across) = ray(degrees.to_radians(), x, z);
            along > BASIN_RIM && across.abs() <= 0.6
        });
        if y == SURFACE_Y {
            return self.foyer_top(channel);
        }
        if channel && (y == SURFACE_Y - 1 || rim < 1.5) {
            return Cell::Magma;
        }
        if self.distance <= BASIN && y == SURFACE_Y - 1 {
            return Cell::Magma;
        }
        if y <= bottom + 1 {
            return underside_tip(side_at(self.degrees), x, y, z);
        }
        if rim < 1.5 {
            return Cell::PolishedBasalt;
        }
        if y >= SURFACE_Y - 1 {
            return Cell::Gloomrock;
        }
        Cell::Basalt
    }

    /// The top of the Foyer: the basin of the forge, the plaza, the paths to the piers, the
    /// channels of embers and the ground of its side.
    fn foyer_top(&self, channel: bool) -> Cell {
        let (x, z) = (self.x, self.z);
        if self.distance <= BASIN || channel {
            return Cell::EmberGlass;
        }
        if self.distance <= BASIN_RIM {
            return Cell::PolishedBasalt;
        }
        if (x, z) == (SPAWN[0].floor() as i32, SPAWN[2].floor() as i32) {
            return Cell::Gold;
        }
        if self.distance <= PLAZA {
            return Cell::PolishedBasalt;
        }
        if self.distance <= PLAZA_RING {
            return Cell::ChiseledGloomrock;
        }
        let path = (0..ISLETS.len())
            .map(slot_angle)
            .chain([FISHER_ANGLE.to_radians()])
            .any(|angle| {
                let (along, across) = ray(angle, x, z);
                along > 0.0 && across.abs() <= 1.1
            });
        if path {
            return Cell::PolishedGloomrock;
        }
        let paved = [(HALL, 5), (TRIAL, 3)]
            .iter()
            .any(|&((cx, cz), reach)| (x - cx).abs() <= reach && (z - cz).abs() <= reach);
        if paved {
            return Cell::PolishedGloomrock;
        }
        ground(side_at(self.degrees), x, z)
    }

    /// What stands on the Foyer: the flame of the forge and its rim, the lantern posts of the
    /// plaza, the beacons of Braise and Givre, the stand of the host of Game Night, the board,
    /// the Hall of Records, the Workshop and the Trial Forge.
    fn foyer_building(&self, y: i32) -> Option<Cell> {
        let (x, z) = (self.x, self.z);
        let h = y - SURFACE_Y;
        if h <= 0 {
            return None;
        }
        if let Some(cell) = flame(0, x, y, z) {
            return Some(cell);
        }
        // the basin's rim, with a campfire at each quarter
        if (BASIN..=BASIN_RIM).contains(&self.distance) {
            let quarter = (x == 0 || z == 0) && (x.abs() == 4 || z.abs() == 4);
            return match h {
                1 => Some(Cell::ChiseledGloomrock),
                2 if quarter => Some(Cell::Campfire),
                _ => None,
            };
        }
        // the lantern posts of the plaza's ring, between the paths
        for post in 0..12 {
            let angle = slot_angle(post) + 15f32.to_radians();
            let (px, pz) = (
                (PLAZA_RING * angle.cos()).floor() as i32,
                (PLAZA_RING * angle.sin()).floor() as i32,
            );
            if (x, z) == (px, pz) {
                return match h {
                    1 | 2 => Some(Cell::Fence),
                    3 => Some(Cell::Lantern),
                    _ => None,
                };
            }
        }
        for ((bx, bz), colour) in FOYER_BEACONS {
            if let Some(cell) = beacon(x - bx, h, z - bz, colour) {
                return Some(cell);
            }
        }
        // the host of Game Night stands between two posts of gold lanterns
        let (hx, hz) = (NIGHT_HOST[0].floor() as i32, NIGHT_HOST[2].floor() as i32);
        if z == hz - 1 && (x == hx - 1 || x == hx + 1) {
            return match h {
                1 | 2 => Some(Cell::Fence),
                3 => Some(Cell::ColouredLantern(YELLOW)),
                _ => None,
            };
        }
        board(x, h, z)
            .or_else(|| hall(x - HALL.0, h, z - HALL.1))
            .or_else(|| workshop(x - WORKSHOP.0, h, z - WORKSHOP.1))
            .or_else(|| trial_forge(x - TRIAL.0, h, z - TRIAL.1))
    }

    /// An islet of the ring.
    fn islet_cell(&self, y: i32) -> Cell {
        let islet = self.islet;
        let slot = islet.slot();
        let (cx, cz) = islet.centre();
        let angle = ((self.z - cz) as f32).atan2((self.x - cx) as f32);
        let edge = islet_edge(slot, angle);
        if self.from_islet > edge {
            return self.pier_cell(y).unwrap_or(Cell::Keep);
        }
        let (along, across) = islet.local(self.x, self.z);
        let h = y - SURFACE_Y;
        if h > 0 {
            return islet_building(islet, along, across, h).unwrap_or(Cell::Keep);
        }
        let rim = edge - self.from_islet;
        let depth =
            2 + (12.0 * (rim / edge).powf(0.8)) as i32 + (hash(self.x, self.z, 4) % 2) as i32;
        let bottom = SURFACE_Y - depth;
        if y < bottom {
            return Cell::Keep;
        }
        if h == 0 {
            return islet_top(islet, along, across, self.x, self.z);
        }
        if y <= bottom + 1 {
            return underside_tip(islet.side, self.x, y, self.z);
        }
        if rim < 1.5 {
            return Cell::PolishedBasalt;
        }
        Cell::Basalt
    }

    /// The piers of the ring: a deck of planks three wide from the Foyer to each islet, with
    /// posts of lanterns of the islet's colour and beams under them.
    fn pier_cell(&self, y: i32) -> Option<Cell> {
        let islet = self.islet;
        let angle = islet.angle();
        let (along, across) = ray(angle, self.x, self.z);
        let (from, to) = (FOYER - 3.0, RING - ISLET + 2.0);
        if !(from..=to).contains(&along) || across.abs() > 2.6 {
            return None;
        }
        let h = y - SURFACE_Y;
        let at_post = (along.floor() as i32).rem_euclid(POST_STEP) == 0;
        let lantern = if islet.open { islet.colour } else { WHITE };
        if across.abs() > 1.6 {
            // a post on each side, at each step
            let post = at_post && across.abs() <= 2.6;
            return match h {
                0 if post => Some(Cell::Planks),
                1 | 2 if post => Some(Cell::Fence),
                3 if post => Some(Cell::ColouredLantern(lantern)),
                -1 if at_post => Some(Cell::Log),
                _ => None,
            };
        }
        match h {
            0 => Some(Cell::Planks),
            -1 if at_post => Some(Cell::Log),
            _ => None,
        }
    }

    /// The Fisher's Pontoon: a narrow pier to a platform with a barrel and two lanterns.
    fn fisher_cell(&self, y: i32) -> Option<Cell> {
        let (along, across) = ray(FISHER_ANGLE.to_radians(), self.x, self.z);
        let h = y - SURFACE_Y;
        let platform =
            (FISHER_END - 2.5..=FISHER_END + 2.5).contains(&along) && across.abs() <= 2.6;
        let walk = (FOYER - 3.0..FISHER_END).contains(&along) && across.abs() <= 1.1;
        if !(platform || walk) {
            return None;
        }
        let corner = platform && along > FISHER_END + 1.5 && across.abs() > 1.6;
        match h {
            0 => Some(Cell::Planks),
            -1 if platform => Some(Cell::Log),
            1 | 2 if corner => Some(Cell::Fence),
            3 if corner => Some(Cell::ColouredLantern(YELLOW)),
            1 if platform && across > 1.6 && (along - FISHER_END).abs() < 0.5 => Some(Cell::Barrel),
            _ => None,
        }
    }
}

/// What the map puts at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    Column::at(x, z).cell(y)
}

/// The cell `h` over the top, `(x, z)` from its centre, of a beacon of `colour`: a plinth, a
/// tube of stained glass round a column of lanterns, and a cap with a lantern on it.
fn beacon(x: i32, h: i32, z: i32, colour: u8) -> Option<Cell> {
    if x.abs() > 1 || z.abs() > 1 {
        return None;
    }
    let core = x == 0 && z == 0;
    match h {
        1 => Some(Cell::PolishedBasalt),
        h if (2..2 + BEACON).contains(&h) => Some(if core {
            Cell::ColouredLantern(colour)
        } else {
            Cell::StainedGlass(colour)
        }),
        h if h == 2 + BEACON => Some(Cell::ChiseledGloomrock),
        h if h == 3 + BEACON && core => Some(Cell::ColouredLantern(colour)),
        _ => None,
    }
}

/// The board of the daily challenges, a panel of planks facing the spawn, framed by columns.
fn board(x: i32, h: i32, z: i32) -> Option<Cell> {
    if z != 4 || !(6..=10).contains(&x) {
        return None;
    }
    let side = x == 6 || x == 10;
    match h {
        1..=3 if side => Some(Cell::PolishedBasalt),
        2 | 3 => Some(Cell::Planks),
        4 => Some(Cell::ChiseledGloomrock),
        5 if x == 8 => Some(Cell::ColouredLantern(YELLOW)),
        _ => None,
    }
}

/// The Hall of Records, `(x, z)` from its centre: four columns under beams, the plinths of the
/// records in two rows facing the aisle, and the plinth of gold of the crowned at its west end;
/// the server stands the statues on them (`network::set_hall`).
fn hall(x: i32, h: i32, z: i32) -> Option<Cell> {
    if x.abs() > 6 || z.abs() > 3 {
        return None;
    }
    let column = x.abs() == 6 && z.abs() == 3;
    if column && (1..=4).contains(&h) {
        return Some(Cell::PolishedBasalt);
    }
    if h == 5 && (z.abs() == 3 || x.abs() == 6) {
        return Some(Cell::ChiseledGloomrock);
    }
    if h == 1 && z.abs() == 2 && HALL_PLINTH_XS.contains(&x) {
        return Some(Cell::ChiseledGloomrock);
    }
    if h == 1 && (x, z) == (HALL_CROWN, 0) {
        return Some(Cell::Wool(YELLOW));
    }
    if h == 4 && x == 0 && z == 0 {
        return Some(Cell::ColouredLantern(YELLOW));
    }
    None
}

/// The Workshop, `(x, z)` from its centre: a counter facing the centre under a striped awning,
/// and a mannequin.
fn workshop(x: i32, h: i32, z: i32) -> Option<Cell> {
    if !(-3..=1).contains(&x) || z.abs() > 2 {
        return None;
    }
    let post = (x == -3 || x == 1) && z.abs() == 2;
    match h {
        1 if x == -3 && z.abs() < 2 => Some(Cell::Planks),
        1..=3 if post => Some(Cell::Fence),
        4 => Some(Cell::Wool(if (z + 2) % 2 == 0 { ORANGE } else { WHITE })),
        1 | 2 if x == 0 && z == 0 => Some(Cell::Wool(LIGHT_BLUE)),
        3 if x == 0 && z == 0 => Some(Cell::Wool(WHITE)),
        _ => None,
    }
}

/// The Trial Forge, `(x, z)` from its centre: a frame of purple sealed with glass, the portal
/// of the experimental modes to come.
fn trial_forge(x: i32, h: i32, z: i32) -> Option<Cell> {
    if z != 0 || x.abs() > 3 {
        return None;
    }
    match (x.abs(), h) {
        (3, 1..=7) => Some(Cell::PolishedBasalt),
        (2, 1..=5) => Some(Cell::Wool(PURPLE)),
        (0..=2, 6) => Some(Cell::Wool(PURPLE)),
        (0..=1, 1..=5) => Some(Cell::StainedGlass(PURPLE)),
        (0..=3, 7) => Some(Cell::ChiseledGloomrock),
        (0, 8) => Some(Cell::Glowcrystal),
        _ => None,
    }
}

/// The top of an islet, `along` and `across` from its centre: its path to the frame, its jump
/// pad, the stand of its host and the ground of its side.
fn islet_top(islet: &Islet, along: i32, across: i32, x: i32, z: i32) -> Cell {
    let side = islet.pad_side();
    let (pad_along, pad_across) = (0, 4 * side);
    if (along - pad_along).abs() <= 1 && (across - pad_across).abs() <= 1 {
        let ring = match islet.side {
            Side::Braise => ORANGE,
            Side::Givre => LIGHT_BLUE,
            Side::Amethyst => PURPLE,
        };
        return match ((along - pad_along).abs(), (across - pad_across).abs()) {
            (0, 0) => Cell::Gold,
            (1, 1) => Cell::PolishedBasalt,
            _ => Cell::Wool(ring),
        };
    }
    if islet.host.is_some() && along.abs() <= 1 && (across + 5 * side).abs() <= 1 {
        return Cell::ChiseledGloomrock;
    }
    if across.abs() <= 1 && along <= FRAME_ALONG + 1 {
        return Cell::PolishedGloomrock;
    }
    ground(islet.side, x, z)
}

/// What stands on an islet, `h` over its top: the frame of its portal, its beacon, and the posts
/// of its host's stand.
fn islet_building(islet: &Islet, along: i32, across: i32, h: i32) -> Option<Cell> {
    if along == FRAME_ALONG && across.abs() <= 3 {
        let rim = if islet.open { islet.colour } else { GRAY };
        return match (across.abs(), h) {
            (3, 1..=7) => Some(Cell::PolishedBasalt),
            (2, 1..=5) | (0..=2, 6) => Some(Cell::Wool(rim)),
            (0..=1, 1..=5) => None,
            (0..=3, 7) => Some(Cell::ChiseledGloomrock),
            (3, 8) if islet.open => Some(Cell::ColouredLantern(islet.colour)),
            (0, 8) if islet.open => Some(Cell::Glowcrystal),
            _ => None,
        };
    }
    if islet.open {
        if let Some(cell) = beacon(along - 6, h, across, islet.colour) {
            return Some(cell);
        }
    }
    if islet.host.is_some() {
        let side = islet.pad_side();
        if along.abs() == 1 && across == -6 * side {
            return match h {
                1 | 2 => Some(Cell::Fence),
                3 => Some(Cell::ColouredLantern(islet.colour)),
                _ => None,
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    fn is_solid(cell: Cell) -> bool {
        !matches!(
            cell,
            Cell::Keep | Cell::Fence | Cell::Lantern | Cell::ColouredLantern(_) | Cell::Campfire
        )
    }

    /// Whether a player may stand with its feet in the cell `(x, y, z)`: ground under it, and
    /// room for its body.
    fn standable(x: i32, y: i32, z: i32) -> bool {
        is_solid(cell(x, y - 1, z))
            && cell(x, y, z) == Cell::Keep
            && cell(x, y + 1, z) == Cell::Keep
    }

    #[test]
    fn the_spawn_stands_on_the_gold_block_south_of_the_forge() {
        let [x, y, z] = SPAWN;
        let (x, y, z) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
        assert_eq!(cell(x, y - 1, z), Cell::Gold);
        assert!(standable(x, y, z));
        assert!(!fallen(SPAWN));
        assert_eq!(portal_at(SPAWN), None);
        assert_eq!(pad_at(SPAWN), None);
        // the forge burns at the centre, its lava closed in
        assert_eq!(cell(0, SURFACE_Y + 1, 0), Cell::Lava);
        assert_eq!(cell(0, SURFACE_Y, 0), Cell::EmberGlass);
    }

    #[test]
    fn the_flame_grows_with_the_rounds_and_its_lava_never_touches_the_air() {
        assert_eq!(
            [0, 1, 9, 10, 29, 30, 79, 80, 1000].map(flame_stage),
            [0, 1, 1, 2, 2, 3, 3, 4, 4]
        );
        let mut sizes = Vec::new();
        for stage in 0..FLAME_STAGES.len() {
            let mut size = 0;
            for x in -6..6 {
                for z in -6..6 {
                    for y in SURFACE_Y - 1..SURFACE_Y + 20 {
                        let Some(found) = flame(stage, x, y, z) else {
                            continue;
                        };
                        let laid = flame_cells(stage);
                        assert!(
                            laid.contains(&([x, y, z], found)),
                            "stage {stage} at ({x}, {y}, {z})"
                        );
                        // within the basin, which the rim closes
                        assert!(in_basin(x, z), "({x}, {z})");
                        size += 1;
                        if found == Cell::Lava {
                            for (dx, dy, dz) in [
                                (1, 0, 0),
                                (-1, 0, 0),
                                (0, 1, 0),
                                (0, -1, 0),
                                (0, 0, 1),
                                (0, 0, -1),
                            ] {
                                let next = flame(stage, x + dx, y + dy, z + dz).unwrap_or(cell(
                                    x + dx,
                                    y + dy,
                                    z + dz,
                                ));
                                assert!(is_solid(next) || next == Cell::Lava, "stage {stage}");
                            }
                        }
                    }
                }
            }
            sizes.push(size);
        }
        // a stage's cells clear the others' and leave the rim
        for ([x, y, z], _) in flame_cells(0) {
            assert!(matches!(
                cell(x, y, z),
                Cell::Keep | Cell::Lava | Cell::EmberGlass | Cell::FlameGlass
            ));
        }
        assert!(sizes.windows(2).all(|pair| pair[0] < pair[1]), "{sizes:?}");
    }

    #[test]
    fn each_open_portal_is_the_open_frame_of_its_islet() {
        for islet in ISLETS {
            let [x, y, z] = islet.sill();
            assert!(is_solid(cell(x, y, z)), "{}", islet.game);
            // walking in through the opening, from the path
            let feet = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
            for height in 1..=4 {
                assert_eq!(cell(x, y + height, z), Cell::Keep, "{}", islet.game);
            }
            let (along, _) = islet.local(x, z);
            let (bx, bz) = islet.world(along - 1, 0);
            assert!(standable(bx, y + 1, bz), "{}", islet.game);
            if islet.open {
                assert_eq!(portal_at(feet), Some(&islet));
                assert_eq!(portal(islet.game), Some(&islet));
                assert_eq!(
                    cell(x - 0, y + 6, z),
                    Cell::Wool(islet.colour),
                    "{}",
                    islet.game
                );
            } else {
                assert_eq!(portal_at(feet), None);
                assert_eq!(portal(islet.game), None);
                assert_eq!(cell(x, y + 6, z), Cell::Wool(GRAY), "{}", islet.game);
            }
            assert_eq!(islet_near(feet), Some(&islet));
        }
        let open: Vec<&str> = ISLETS.iter().filter(|i| i.open).map(|i| i.game).collect();
        assert_eq!(
            open,
            [
                "replica",
                "floor",
                "course",
                "wall",
                "front",
                "firebrand",
                "pass",
                "arena",
                "rail",
                "trapline",
                "descent",
                "hearths"
            ]
        );
        assert_eq!(portal("course").map(|islet| islet.name), Some("The Maze"));
        assert_eq!(portal("pass").map(|islet| islet.host), Some(Some("mason")));
        assert_eq!(
            portal("hearths").map(|islet| islet.host),
            Some(Some("smith"))
        );
        assert_eq!(portal("nope"), None);
    }

    #[test]
    fn the_zones_are_apart_and_none_holds_the_foyer() {
        for x in -REACH..=REACH {
            for z in -REACH..=REACH {
                for y in SURFACE_Y - 2..=SURFACE_Y + 6 {
                    let held = ISLETS.iter().filter(|i| i.zone_holds(x, y, z)).count();
                    assert!(held <= 1);
                    if x * x + z * z < 45 * 45 {
                        assert_eq!(held, 0);
                    }
                }
            }
        }
    }

    /// The cells a player standing at the spawn can walk to over the islands, a step up at a
    /// time or down any drop that stays on them, without jumping over a gap.
    fn walkable_from_spawn() -> HashSet<(i32, i32, i32)> {
        let (sx, sy, sz) = (
            SPAWN[0].floor() as i32,
            SPAWN[1] as i32,
            SPAWN[2].floor() as i32,
        );
        let mut seen = HashSet::from([(sx, sy, sz)]);
        let mut queue = VecDeque::from([(sx, sy, sz)]);
        while let Some((x, y, z)) = queue.pop_front() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, nz) = (x + dx, z + dz);
                if nx.abs() > REACH || nz.abs() > REACH {
                    continue;
                }
                for ny in [y, y + 1, y - 1, y - 2] {
                    if standable(nx, ny, nz)
                        && (ny <= y || cell(x, y + 2, z) == Cell::Keep)
                        && seen.insert((nx, ny, nz))
                    {
                        queue.push_back((nx, ny, nz));
                        break;
                    }
                }
            }
        }
        seen
    }

    #[test]
    fn every_portal_and_pad_is_walked_to_from_the_spawn_and_every_pad_lands_on_the_next_islet() {
        let walked = walkable_from_spawn();
        for islet in ISLETS {
            let [x, y, z] = islet.sill();
            let (bx, bz) = islet.world(FRAME_ALONG - 1, 0);
            assert!(
                walked.contains(&(bx, y + 1, bz)),
                "the way to {}",
                islet.game
            );
            assert!(
                walked.contains(&(x, y + 1, z)),
                "the portal of {}",
                islet.game
            );
            let [px, py, pz] = islet.pad();
            assert!(
                walked.contains(&(px, py + 1, pz)),
                "the pad of {}",
                islet.game
            );
            assert_eq!(cell(px, py, pz), Cell::Gold);
            let feet = [px as f32 + 0.5, (py + 1) as f32, pz as f32 + 0.5];
            assert_eq!(pad_at(feet), Some(&islet));
            if let Some(host) = islet.host_feet() {
                let [hx, hy, hz] = host.map(|at| at.floor() as i32);
                assert!(walked.contains(&(hx, hy, hz)), "the host of {}", islet.game);
            }
        }
        for [hx, hy, hz] in [NIGHT_HOST, WORKSHOP_HOST, HALL_HOST] {
            assert!(walked.contains(&(hx.floor() as i32, hy as i32, hz.floor() as i32)));
        }
        assert_eq!(place_near(WORKSHOP_HOST), Some(Place::Workshop));
        assert_eq!(place_near(HALL_HOST), Some(Place::HallOfRecords));
    }

    #[test]
    fn a_jump_pad_launch_flies_clear_of_every_block_to_the_landing_of_the_next_islet() {
        for islet in ISLETS {
            let [px, py, pz] = islet.pad();
            let from = [px as f32 + 0.5, (py + 1) as f32, pz as f32 + 0.5];
            let velocity = pad_launch(&islet);
            let speed = velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
            assert!(speed < 50.0, "{}: {speed}", islet.game);
            let next = islet.next();
            let [lx, ly, lz] = next.landing();
            assert!(standable(lx, ly + 1, lz), "the landing on {}", next.game);
            // the flight, until its feet are back down at the landing's height
            let mut at = from;
            let mut vy = velocity[1];
            let dt = 0.001;
            let mut steps = 0;
            loop {
                at = [
                    at[0] + velocity[0] * dt,
                    at[1] + vy * dt,
                    at[2] + velocity[2] * dt,
                ];
                vy -= GRAVITY * dt;
                steps += 1;
                if vy < 0.0 && at[1] <= (ly + 1) as f32 {
                    break;
                }
                // clear of the blocks once off the pad, the corners of its box too
                if at[1] > (py + 2) as f32 {
                    for (ox, oz) in [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)] {
                        for oy in [0.0, 0.9, 1.8] {
                            let c = cell(
                                (at[0] + ox).floor() as i32,
                                (at[1] + oy).floor() as i32,
                                (at[2] + oz).floor() as i32,
                            );
                            assert!(
                                !is_solid(c),
                                "{} -> {}: {c:?} at {at:?}",
                                islet.game,
                                next.game
                            );
                        }
                    }
                }
                assert!(steps < 10_000);
            }
            let landed = [at[0] - (lx as f32 + 0.5), at[2] - (lz as f32 + 0.5)];
            assert!(landed[0].abs() < 0.1 && landed[1].abs() < 0.1, "{landed:?}");
        }
    }

    #[test]
    fn la_voie_du_vertige_is_a_run_of_jumps_from_the_foyer_and_back_with_twelve_embers() {
        let ledges = voie();
        assert!(ledges.len() > 30, "{}", ledges.len());
        assert_eq!(embers().len(), EMBERS);
        let walked = walkable_from_spawn();
        // its first ledge is a drop from the Foyer's edge, its last a step up to it
        let near_top = |ledge: &Ledge, up: i32| {
            ledge.cells.iter().any(|&(x, z)| {
                [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (2, 0),
                    (-2, 0),
                    (0, 2),
                    (0, -2),
                ]
                .iter()
                .any(|&(dx, dz)| walked.contains(&(x + dx, ledge.y + up, z + dz)))
            })
        };
        assert!(near_top(&ledges[0], 3), "the start");
        assert!(near_top(ledges.last().unwrap(), 2), "the end");
        for (index, ledge) in ledges.iter().enumerate() {
            for &(x, z) in &ledge.cells {
                assert_eq!(cell(x, ledge.y, z), Cell::Basalt, "ledge {index}");
                // room for the body over it, under the piers too
                let ember = ledge.ember == Some((x, z));
                for up in 1..=2 {
                    let over = cell(x, ledge.y + up, z);
                    assert!(
                        over == Cell::Keep || (ember && up == 1),
                        "ledge {index} at ({x}, {}, {z}): {over:?}",
                        ledge.y + up
                    );
                }
            }
            if let Some(next) = ledges.get(index + 1) {
                // a jump: at most a cell up, a gap of at most two cells
                assert!(
                    next.y - ledge.y <= 1 && ledge.y - next.y <= 3,
                    "ledge {index}"
                );
                let gap = ledge
                    .cells
                    .iter()
                    .flat_map(|&(x, z)| {
                        next.cells
                            .iter()
                            .map(move |&(a, b)| (x - a).abs().max((z - b).abs()))
                    })
                    .min()
                    .unwrap();
                assert!(gap <= 3, "ledge {index}: {gap}");
            }
        }
        // the embers are taken by passing by them
        for (number, [x, y, z]) in embers().into_iter().enumerate() {
            assert_eq!(cell(x, y, z), Cell::ColouredLantern(ORANGE));
            let feet = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            assert_eq!(ember_at(feet), Some(number));
        }
        assert_eq!(ember_at(SPAWN), None);
    }

    #[test]
    fn the_places_of_the_foyer_are_found_near_them_and_apart() {
        for place in Place::ALL {
            let ((x, z), _) = place.centre();
            let feet = [x as f32 + 0.5, (SURFACE_Y + 1) as f32, z as f32 + 0.5];
            assert_eq!(place_near(feet), Some(place), "{place:?}");
        }
        assert_eq!(place_near(SPAWN), None);
        // the Hall of Records has a plinth under each statue, nothing over it
        for (feet, _, slot) in hall_plinths() {
            let (x, y, z) = (
                feet[0].floor() as i32,
                feet[1] as i32,
                feet[2].floor() as i32,
            );
            let plinth = match slot {
                HallSlot::Record(_) => Cell::ChiseledGloomrock,
                HallSlot::Crown => Cell::Wool(YELLOW),
            };
            assert_eq!(cell(x, y - 1, z), plinth, "{slot:?}");
            assert_eq!((cell(x, y, z), cell(x, y + 1, z)), (Cell::Keep, Cell::Keep));
        }
    }

    #[test]
    fn the_map_stays_in_its_region_and_the_same_for_the_same_cell() {
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in (x0 - 3..=x1 + 3).step_by(2) {
            for z in (z0 - 3..=z1 + 3).step_by(2) {
                let column = Column::at(x, z);
                for y in y0 - 3..=y1 + 3 {
                    let found = column.cell(y);
                    assert_eq!(found, cell(x, y, z));
                    if found != Cell::Keep {
                        assert!(
                            (x0..=x1).contains(&x)
                                && (y0..=y1).contains(&y)
                                && (z0..=z1).contains(&z),
                            "({x}, {y}, {z}) is out of the region"
                        );
                    }
                }
            }
        }
    }
}
