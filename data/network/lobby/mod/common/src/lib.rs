//! The map of the lobby of the official network, shared by its two mods: a floating island over
//! the void, with the spawn on a plaza at its centre and a portal per game of the network at the
//! end of a path of its colour. `worldgen` lays it into the chunks (`cell`), `gameplay` tests the
//! players against its zones (`portal_at`, `fallen`): both read the same constants, so the zones
//! are where the frames stand.
//!
//! The island's top is at `SURFACE_Y`, the height of the block a new player of a void world stands
//! on (`server::world::generation::VOID_SPAWN_HEIGHT`). Pure, with no dependency: tested natively.

/// The height of the island's top, its grass and its plaza.
pub const SURFACE_Y: i32 = 64;
/// Where the players appear and respawn: their feet, on the gold block at the island's centre.
pub const SPAWN: [f32; 3] = [0.5, (SURFACE_Y + 1) as f32, 0.5];
/// Feet under this height have fallen off the island: they go back to `SPAWN`.
pub const FALL_Y: f32 = (BOTTOM_Y - 4) as f32;
/// The lowest cell of the island's rock.
pub const BOTTOM_Y: i32 = SURFACE_Y - DEPTH - 2;
/// The deepest the island's rock goes under its centre, before its crags.
const DEPTH: i32 = 20;
/// The island's radius, before the waves of its edge.
const RADIUS: f32 = 21.0;
/// The distance from the centre of each portal's frame.
pub const PORTAL_DISTANCE: i32 = 16;
/// The radius of the plaza around the spawn, and of its ring.
const PLAZA: f32 = 5.5;
const RING: f32 = 6.5;
/// The trees of the island, by the column of their trunk: two in the south, either side of the
/// paths of Replica and The Wall, one in the north-east.
const TREES: [(i32, i32); 3] = [(-9, 9), (10, 8), (9, -10)];

/// A portal of the lobby: the game its zone queues for, the way from the centre it stands at, and
/// its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portal {
    /// The game's id in the hub's catalogue (`network.toml`), which `/play` takes too.
    pub game: &'static str,
    /// Its English name, as the catalogue's.
    pub name: &'static str,
    /// The unit step, on x or z, from the centre to the portal.
    pub dir: (i32, i32),
    /// How far the portal stands across its way, to the right: two portals share a side of the
    /// island side by side.
    pub shift: i32,
    /// The colour of its frame, its path and its lanterns: a prefix of the dyed blocks
    /// (`<colour>_wool`, `<colour>_lantern`).
    pub colour: &'static str,
}

/// The portals: Collapse and Firebrand side by side north (Firebrand on the east), The Maze and
/// The Front side by side east (The Front on the south), Arena west, Replica and The Wall side
/// by side south (Replica on the east).
pub const PORTALS: [Portal; 7] = [
    Portal {
        game: "floor",
        name: "Collapse",
        dir: (0, -1),
        shift: -4,
        colour: "light_blue",
    },
    Portal {
        game: "firebrand",
        name: "Firebrand",
        dir: (0, -1),
        shift: 4,
        colour: "magenta",
    },
    Portal {
        game: "course",
        name: "The Maze",
        dir: (1, 0),
        shift: -4,
        colour: "lime",
    },
    Portal {
        game: "front",
        name: "The Front",
        dir: (1, 0),
        shift: 4,
        colour: "cyan",
    },
    Portal {
        game: "arena",
        name: "Arena",
        dir: (-1, 0),
        shift: 0,
        colour: "red",
    },
    Portal {
        game: "replica",
        name: "Replica",
        dir: (0, 1),
        shift: -4,
        colour: "yellow",
    },
    Portal {
        game: "wall",
        name: "The Wall",
        dir: (0, 1),
        shift: 4,
        colour: "orange",
    },
];

/// The portal of `game`, if the lobby has one.
pub fn portal(game: &str) -> Option<&'static Portal> {
    PORTALS.iter().find(|portal| portal.game == game)
}

impl Portal {
    /// The coordinates of the cell `(x, z)` in the frame of this portal: how far it is from the
    /// centre along the portal's way, and how far across from its middle (positive to the right).
    fn local(&self, x: i32, z: i32) -> (i32, i32) {
        let (dx, dz) = self.dir;
        (x * dx + z * dz, x * -dz + z * dx - self.shift)
    }

    /// The cell `along` the portal's way and `across` it from its middle, in the world.
    fn world(&self, along: i32, across: i32) -> (i32, i32) {
        let (dx, dz) = self.dir;
        let across = across + self.shift;
        (dx * along - dz * across, dz * along + dx * across)
    }

    /// The cell at the centre of the frame's sill, the middle of its opening's bottom row.
    pub fn sill(&self) -> [i32; 3] {
        let (x, z) = self.world(PORTAL_DISTANCE, 0);
        [x, SURFACE_Y, z]
    }

    /// Whether the cell `(x, y, z)` is in the zone of this portal: the opening of its frame, and
    /// the cells just before and after it, from the floor to its lintel.
    pub fn zone_holds(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (PORTAL_DISTANCE - 1..=PORTAL_DISTANCE + 1).contains(&along)
            && across.abs() <= 1
            && (SURFACE_Y + 1..=SURFACE_Y + 4).contains(&y)
    }

    /// Whether the cell `(x, y, z)` is near enough the portal for its name to be shown.
    pub fn near(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (PORTAL_DISTANCE - 6..=PORTAL_DISTANCE + 3).contains(&along)
            && across.abs() <= 4
            && (SURFACE_Y - 2..=SURFACE_Y + 8).contains(&y)
    }
}

/// The cell of feet at `(x, y, z)`, a position in blocks.
fn cell_of(feet: [f32; 3]) -> (i32, i32, i32) {
    (
        feet[0].floor() as i32,
        feet[1].floor() as i32,
        feet[2].floor() as i32,
    )
}

/// The portal whose zone holds feet at `feet`, if any.
pub fn portal_at(feet: [f32; 3]) -> Option<&'static Portal> {
    let (x, y, z) = cell_of(feet);
    PORTALS.iter().find(|portal| portal.zone_holds(x, y, z))
}

/// The portal feet at `feet` are near, if any.
pub fn portal_near(feet: [f32; 3]) -> Option<&'static Portal> {
    let (x, y, z) = cell_of(feet);
    PORTALS.iter().find(|portal| portal.near(x, y, z))
}

/// Whether feet at `feet` fell off the island.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// The box of cells the island fills, both corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let reach = RADIUS as i32 + 4;
    (
        [-reach, BOTTOM_Y - 1, -reach],
        [reach, SURFACE_Y + 12, reach],
    )
}

/// What a cell of the map holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Left as the engine made it: the void's air.
    Keep,
    Grass,
    Dirt,
    Stone,
    Cobblestone,
    /// The plaza around the spawn, and its ring.
    Plaza,
    PlazaRing,
    /// The block the players appear on.
    Spawn,
    /// The paths, frames and lanterns of a portal, by its index in `PORTALS`.
    Path(usize),
    Frame(usize),
    Lantern(usize),
    /// The light over the middle of a frame's lintel.
    Crystal,
    /// The posts of the plaza's lanterns, and their lanterns.
    Fence,
    Lamp,
    Log,
    Leaves,
    TallGrass,
    Dandelion,
    Poppy,
}

/// A hash of a column, for the crags under the island and the plants over it.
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

/// The radius of the island's edge towards `(x, z)`: a circle with a few soft waves.
fn edge(x: f32, z: f32) -> f32 {
    let angle = z.atan2(x);
    RADIUS + 1.5 * (3.0 * angle + 0.7).sin() + (5.0 * angle).cos()
}

/// The lowest cell of the island's rock in the column `(x, z)`, if the island covers it.
fn underside(x: i32, z: i32) -> Option<i32> {
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    let distance = (fx * fx + fz * fz).sqrt();
    let edge = edge(fx, fz);
    if distance > edge {
        return None;
    }
    // a cone with a rounded top, deepest under the centre, and crags of 0 to 2 cells
    let depth = 1.0 + (DEPTH - 1) as f32 * (1.0 - distance / edge).powf(0.8);
    let crag = if distance < edge - 1.5 {
        (hash(x, z, 1) % 3) as i32
    } else {
        0
    };
    Some(SURFACE_Y - depth as i32 - crag)
}

/// The tree whose trunk or leaves fill `(x, y, z)`, as the cell it is.
fn tree(x: i32, y: i32, z: i32) -> Option<Cell> {
    for (tx, tz) in TREES {
        let (dx, dy, dz) = (x - tx, y - SURFACE_Y, z - tz);
        if dx == 0 && dz == 0 && (1..=5).contains(&dy) {
            return Some(Cell::Log);
        }
        let reach = match dy {
            4 | 5 => 2,
            6 => 1,
            _ => continue,
        };
        // the corners of the wide layers are cut, every other one kept by the hash
        let corner = dx.abs() == 2 && dz.abs() == 2;
        if dx.abs() <= reach
            && dz.abs() <= reach
            && !(corner && hash(x, z, y as u32).is_multiple_of(2))
        {
            return Some(Cell::Leaves);
        }
    }
    None
}

/// Whether the column `(x, z)` is the plaza's, a path's or near a portal: no plant grows there.
fn kept_clear(x: i32, z: i32) -> bool {
    let distance = ((x as f32 + 0.5).powi(2) + (z as f32 + 0.5).powi(2)).sqrt();
    distance <= RING + 1.0
        || PORTALS.iter().any(|portal| {
            let (along, across) = portal.local(x, z);
            along >= 6 && across.abs() <= 3
        })
}

/// What the map puts at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    // the portals: their frames, their lanterns and their paths
    for (index, portal) in PORTALS.iter().enumerate() {
        let (along, across) = portal.local(x, z);
        if along == PORTAL_DISTANCE && across.abs() <= 2 {
            let height = y - SURFACE_Y;
            match height {
                0 | 5 => return Cell::Frame(index),
                1..=4 if across.abs() == 2 => return Cell::Frame(index),
                1..=4 => return Cell::Keep,
                6 if across.abs() == 2 => return Cell::Lantern(index),
                6 if across == 0 => return Cell::Crystal,
                _ => {}
            }
        }
        // a portal aside starts its path at the plaza's ring
        let from = if portal.shift == 0 { 7 } else { 3 };
        let distance = ((x as f32 + 0.5).powi(2) + (z as f32 + 0.5).powi(2)).sqrt();
        if y == SURFACE_Y
            && (from..PORTAL_DISTANCE).contains(&along)
            && across.abs() <= 1
            && distance > RING
        {
            return Cell::Path(index);
        }
    }
    if let Some(cell) = tree(x, y, z) {
        return cell;
    }
    let Some(bottom) = underside(x, z) else {
        return Cell::Keep;
    };
    let distance = ((x as f32 + 0.5).powi(2) + (z as f32 + 0.5).powi(2)).sqrt();
    if y == SURFACE_Y + 1 {
        // the plaza's lantern posts, on its ring at the four diagonals
        if x.abs() == 4 && z.abs() == 4 {
            return Cell::Fence;
        }
        if kept_clear(x, z) || tree(x, y - 1, z).is_some() {
            return Cell::Keep;
        }
        return match hash(x, z, 7) % 40 {
            0..=4 => Cell::TallGrass,
            5 => Cell::Dandelion,
            6 => Cell::Poppy,
            _ => Cell::Keep,
        };
    }
    if y == SURFACE_Y + 2 && x.abs() == 4 && z.abs() == 4 {
        return Cell::Fence;
    }
    if y == SURFACE_Y + 3 && x.abs() == 4 && z.abs() == 4 {
        return Cell::Lamp;
    }
    if y > SURFACE_Y || y < bottom {
        return Cell::Keep;
    }
    if y == SURFACE_Y {
        return if x == 0 && z == 0 {
            Cell::Spawn
        } else if distance <= PLAZA {
            Cell::Plaza
        } else if distance <= RING {
            Cell::PlazaRing
        } else {
            Cell::Grass
        };
    }
    if y >= SURFACE_Y - 3 {
        return Cell::Dirt;
    }
    if y <= bottom + 1 && hash(x, z, y as u32).is_multiple_of(3) {
        return Cell::Cobblestone;
    }
    Cell::Stone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spawn_stands_on_the_gold_block_at_the_top_of_the_island() {
        let [x, y, z] = SPAWN;
        let (x, y, z) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
        assert_eq!(cell(x, y - 1, z), Cell::Spawn);
        assert_eq!(cell(x, y, z), Cell::Keep);
        assert_eq!(cell(x, y + 1, z), Cell::Keep);
        assert!(!fallen(SPAWN));
        assert_eq!(portal_at(SPAWN), None);
    }

    #[test]
    fn each_zone_is_the_open_frame_of_its_portal_over_the_island() {
        for portal in PORTALS {
            let [x, y, z] = portal.sill();
            assert_eq!(
                cell(x, y, z),
                Cell::Frame(index_of(&portal)),
                "{}",
                portal.game
            );
            // walking in through the opening, from the path
            let feet = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
            assert_eq!(portal_at(feet), Some(&portal));
            for height in 1..=4 {
                assert_eq!(cell(x, y + height, z), Cell::Keep, "{}", portal.game);
            }
            // the ground under the zone holds the players up
            let before = [x - portal.dir.0, y, z - portal.dir.1];
            assert_eq!(
                cell(before[0], before[1], before[2]),
                Cell::Path(index_of(&portal))
            );
            let after = [x + portal.dir.0, y, z + portal.dir.1];
            assert!(matches!(
                cell(after[0], after[1], after[2]),
                Cell::Grass | Cell::Dirt
            ));
        }
    }

    fn index_of(portal: &Portal) -> usize {
        PORTALS.iter().position(|p| p == portal).unwrap()
    }

    #[test]
    fn the_zones_are_apart_and_none_holds_the_plaza() {
        for x in -30..=30 {
            for z in -30..=30 {
                for y in SURFACE_Y - 2..=SURFACE_Y + 6 {
                    let held = PORTALS.iter().filter(|p| p.zone_holds(x, y, z)).count();
                    assert!(held <= 1);
                    if (x * x + z * z) < 100 {
                        assert_eq!(held, 0);
                    }
                }
            }
        }
        assert_eq!(portal("course").map(|p| p.name), Some("The Maze"));
        assert_eq!(portal("wall").map(|p| p.name), Some("The Wall"));
        // the two portals of the south stand apart, their frames whole
        let [replica, wall] = [portal("replica").unwrap(), portal("wall").unwrap()];
        assert_eq!(
            (replica.sill(), wall.sill()),
            ([4, SURFACE_Y, 16], [-4, SURFACE_Y, 16])
        );
        for x in -7..=7 {
            let frames = PORTALS
                .iter()
                .filter(|p| p.local(x, 16).0 == PORTAL_DISTANCE && p.local(x, 16).1.abs() <= 2)
                .count();
            assert!(frames <= 1, "{x}");
        }
        // and the two of the east
        let [course, front] = [portal("course").unwrap(), portal("front").unwrap()];
        assert_eq!(
            (course.sill(), front.sill()),
            ([16, SURFACE_Y, -4], [16, SURFACE_Y, 4])
        );
        assert_eq!(portal("nope"), None);
    }

    #[test]
    fn the_island_stays_in_its_region_and_its_fall_is_under_it() {
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 4..=x1 + 4 {
            for z in z0 - 4..=z1 + 4 {
                for y in y0 - 4..=y1 + 4 {
                    if cell(x, y, z) != Cell::Keep {
                        assert!(
                            (x0..=x1).contains(&x)
                                && (y0..=y1).contains(&y)
                                && (z0..=z1).contains(&z),
                            "({x}, {y}, {z}) is out of the region"
                        );
                        assert!((y as f32) > FALL_Y);
                    }
                }
            }
        }
        // the island is whole under the paths to the portals
        for portal in PORTALS {
            for step in 0..=PORTAL_DISTANCE + 1 {
                for across in -2..=2 {
                    let (x, z) = portal.world(step, across);
                    assert!(underside(x, z).is_some(), "{} at {step}", portal.game);
                }
            }
        }
    }
}
