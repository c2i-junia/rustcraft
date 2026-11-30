//! The great structures: a temple buried in the desert, a fortress fallen on the mountains and
//! a city sunk on the sea floor. Rare and large, each is a dungeon of its own kind
//! (`DungeonKind::GREAT`): its guards, its guardian in its main hall (`mob::guardians`), its
//! chests, and a vault walled with wardstone, which nothing breaks, behind a door only the
//! signal opens. A puzzle opens it:
//!
//! - the temple: four levers on the wall of the hall, each under a glyph; the one under the gold
//!   (the sun, as on its obelisks) opens the vault, the others shoot arrows at the legs of who
//!   pulled them. Its corridor has plates that fire ejectors, and a pit;
//! - the fortress: the door opens while something weighs on the plate in the niche beside it,
//!   too low for a player: an item thrown in;
//! - the city: four levers under four colours, as in the temple; the one of the colour of the
//!   mosaic of its plaza opens the vault, the others pour water. Its vault and its guardian are
//!   in a dome that keeps its air, entered from below through a flooded passage.
//!
//! A lever inside each vault opens its door again from within. The plans are built by code,
//! a box at a time, into layers of characters (`blueprints`), once.

use std::ops::RangeInclusive;
use std::sync::OnceLock;

use shared::world::BlockId;

use super::blueprints::Blueprint;
use super::DungeonKind;

/// The ground a great structure is set on: what fills the columns under its floor down to the
/// terrain, how deep at most, and whether the sea over it is cleared up to its surface.
pub struct Ground {
    pub fill: BlockId,
    pub depth: i32,
    pub under_water: bool,
}

impl Ground {
    pub fn of(kind: DungeonKind) -> Option<Ground> {
        let (fill, depth, under_water) = match kind {
            DungeonKind::Temple => (BlockId::Sand, 8, false),
            DungeonKind::Fortress => (BlockId::Cobblestone, 12, false),
            DungeonKind::SunkenCity => (BlockId::Gravel, 6, true),
            _ => return None,
        };
        Some(Ground {
            fill,
            depth,
            under_water,
        })
    }
}

/// The plan of the great structure `kind`.
pub fn blueprint(kind: DungeonKind) -> &'static Blueprint {
    static TEMPLE: OnceLock<Blueprint> = OnceLock::new();
    static FORTRESS: OnceLock<Blueprint> = OnceLock::new();
    static CITY: OnceLock<Blueprint> = OnceLock::new();
    match kind {
        DungeonKind::Temple => TEMPLE.get_or_init(temple),
        DungeonKind::Fortress => FORTRESS.get_or_init(fortress),
        DungeonKind::SunkenCity => CITY.get_or_init(city),
        _ => panic!("{kind:?} is no great structure"),
    }
}

/// A plan being built: its cells by layer, row and column, the heights given from the floor
/// under its door (0), its lowest layer at `lowest`.
struct Plan {
    width: i32,
    depth: i32,
    lowest: i32,
    highest: i32,
    cells: Vec<char>,
}

type Span = RangeInclusive<i32>;

impl Plan {
    fn new(width: i32, depth: i32, heights: Span) -> Self {
        let layers = heights.end() - heights.start() + 1;
        Plan {
            width,
            depth,
            lowest: *heights.start(),
            highest: *heights.end(),
            cells: vec![' '; (width * depth * layers) as usize],
        }
    }

    /// Sets the cell at column `x`, height `h` and row `z`.
    fn set(&mut self, x: i32, h: i32, z: i32, c: char) {
        assert!(
            (0..self.width).contains(&x)
                && (self.lowest..=self.highest).contains(&h)
                && (0..self.depth).contains(&z),
            "({x}, {h}, {z}) out of the plan"
        );
        let layer = h - self.lowest;
        self.cells[((layer * self.depth + z) * self.width + x) as usize] = c;
    }

    /// Fills the box of the columns `xs`, the heights `hs` and the rows `zs` with `c`.
    fn fill(&mut self, xs: Span, hs: Span, zs: Span, c: char) {
        for h in hs {
            for z in zs.clone() {
                for x in xs.clone() {
                    self.set(x, h, z, c);
                }
            }
        }
    }

    /// A room: the box filled with `wall`, then its inside, one cell in, with `inside`.
    fn room(&mut self, xs: Span, hs: Span, zs: Span, wall: char, inside: char) {
        self.fill(xs.clone(), hs.clone(), zs.clone(), wall);
        let inner = |s: &Span| s.start() + 1..=s.end() - 1;
        self.fill(inner(&xs), inner(&hs), inner(&zs), inside);
    }

    /// Its layers, as `Blueprint` holds them: kept for the life of the process.
    fn into_blueprint(self, door: i32) -> Blueprint {
        let layers: Vec<&'static [&'static str]> = self
            .cells
            .chunks((self.width * self.depth) as usize)
            .map(|layer| {
                let rows: Vec<&'static str> = layer
                    .chunks(self.width as usize)
                    .map(|row| &*Box::leak(row.iter().collect::<String>().into_boxed_str()))
                    .collect();
                &*Box::leak(rows.into_boxed_slice())
            })
            .collect();
        Blueprint {
            lowest: self.lowest,
            door,
            layers: Box::leak(layers.into_boxed_slice()),
        }
    }
}

/// The wall of levers of a vault, in the plan `plan`: its door at the column `door`, at the
/// height `floor` + 1 of the walk, in the row `inner` + 1, behind the wall `inner` that faces
/// the hall; the vault lies beyond. A lever is fixed on the wall at each of `levers`, above an
/// ejector (`traps`, `U` for the right one) and under a glyph (`glyphs`). The right lever, the
/// nearest to the door on its left, carries its power along wires hidden in the wall to the
/// door; a lever inside the vault opens it again.
fn lever_wall(
    plan: &mut Plan,
    (door, floor, inner): (i32, i32, i32),
    levers: [i32; 4],
    right: usize,
    glyphs: [char; 4],
    trap: char,
) {
    let walk = floor + 1;
    // the doorway through the wall, the door in the row behind it
    plan.fill(door..=door, walk..=walk + 1, inner..=inner, '.');
    plan.set(door, walk, inner + 1, 'V');
    plan.set(door, walk + 1, inner + 1, 'v');
    for (i, &x) in levers.iter().enumerate() {
        plan.set(x, walk + 1, inner - 1, 'K');
        plan.set(x, walk, inner, if i == right { 'U' } else { trap });
        plan.set(x, walk + 2, inner, glyphs[i]);
    }
    // the wires, from behind the right lever to beside the door
    let from = levers[right];
    assert!(from < door && levers.iter().all(|&x| x <= from || x > door));
    for x in from..door {
        plan.set(x, walk + 1, inner + 1, '+');
    }
    // within, a lever on the wall beside the door
    plan.set(door + 1, walk + 1, inner + 2, 'k');
}

/// A temple buried in the sands: a terrace with four obelisks on the surface, a stair down a
/// well to a corridor of traps and a pit, a great hall where the Dunecaller waits, and the wall
/// of the four levers before the vault.
fn temple() -> Blueprint {
    let (width, depth) = (25, 43);
    let mut plan = Plan::new(width, depth, -16..=5);
    let cx = 12;
    // the terrace, the sand cleared over it
    plan.fill(2..=22, 0..=0, 0..=13, 'm');
    for x in 2..=22 {
        for z in [0, 13] {
            plan.set(x, 0, z, if x % 2 == 0 { 'y' } else { 'o' });
        }
    }
    plan.fill(2..=22, 1..=3, 0..=13, '.');
    for (x, z) in [(3, 1), (21, 1), (3, 12), (21, 12)] {
        plan.fill(x..=x, 1..=4, z..=z, 'R');
        plan.set(x, 5, z, 'D');
    }
    // the low wall round the well, open to the front
    plan.fill(10..=10, 1..=1, 2..=12, 'P');
    plan.fill(14..=14, 1..=1, 2..=12, 'P');
    plan.fill(10..=14, 1..=1, 12..=12, 'P');
    // the well and its stair, down ten blocks
    plan.fill(10..=14, -11..=0, 2..=11, 'P');
    for k in 0..10 {
        let z = 2 + k;
        plan.fill(11..=13, -1 - k..=-1 - k, z..=z, 'm');
        plan.fill(11..=13, -k..=0, z..=z, '.');
    }
    // the corridor of the traps
    plan.room(10..=14, -11..=-7, 12..=21, 'P', '.');
    plan.fill(11..=13, -11..=-11, 12..=20, 'm');
    plan.fill(11..=13, -10..=-8, 12..=12, '.');
    for z in [14, 15] {
        plan.set(11, -10, z, 'p');
        plan.set(13, -10, z, 'p');
        plan.set(10, -10, z, ')');
        plan.set(14, -10, z, '(');
    }
    // the pit across it, cactus at its bottom, a ladder up its far side
    plan.fill(10..=14, -16..=-12, 16..=19, 'P');
    plan.fill(11..=13, -16..=-16, 17..=18, 's');
    plan.fill(11..=13, -15..=-11, 17..=18, '.');
    plan.set(11, -15, 17, 'Y');
    plan.set(13, -15, 18, 'Y');
    plan.fill(12..=12, -15..=-11, 18..=18, 'X');
    // the great hall
    plan.room(1..=23, -11..=-3, 21..=35, 'P', '.');
    plan.fill(2..=22, -11..=-11, 22..=34, 'm');
    plan.fill(11..=13, -10..=-8, 21..=21, '.');
    for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        plan.set(cx + dx, -11, 28 + dz, 'y');
    }
    plan.set(cx, -11, 28, 'D');
    for d in 2..=4 {
        for (dx, dz) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
            plan.set(cx + dx, -11, 28 + dz, 'o');
        }
    }
    for x in [5, 9, 15, 19] {
        for z in [24, 32] {
            plan.fill(x..=x, -10..=-4, z..=z, 'R');
        }
    }
    for (x, z) in [(6, 28), (18, 28), (12, 24), (12, 32)] {
        plan.set(x, -3, z, 'i');
    }
    plan.set(cx, -10, 27, 'G');
    for (x, z) in [(4, 23), (20, 23), (4, 33), (20, 33), (8, 30), (16, 30)] {
        plan.set(x, -10, z, 'd');
    }
    for (x, z, c) in [(2, 28, 'C'), (22, 28, 'C'), (2, 22, 'A'), (22, 22, 'A')] {
        plan.set(x, -10, z, c);
    }
    // the back wall and the vault, of wardstone
    plan.fill(1..=23, -11..=-3, 35..=36, 'Q');
    plan.room(7..=17, -11..=-6, 35..=42, 'Q', 'Q');
    plan.fill(8..=16, -10..=-8, 37..=41, '.');
    lever_wall(
        &mut plan,
        (cx, -11, 35),
        [6, 9, 15, 18],
        1,
        ['y', 'D', 'o', 'T'],
        'E',
    );
    for (x, c) in [(8, 'Z'), (10, 'D'), (12, 'Z'), (14, 'D'), (16, 'Z')] {
        plan.set(x, -10, 41, c);
    }
    plan.set(cx, -7, 39, 'i');
    plan.into_blueprint(cx)
}

/// A fortress fallen on the mountains: a ruined curtain wall with its towers and its gate round
/// a courtyard, and a keep of three floors, the guard hall, the barracks and the hall of the
/// Iron Castellan, a ladder up its corner. The vault juts from the back of the hall, its door
/// opened by the plate of the niche beside it.
fn fortress() -> Blueprint {
    let (width, depth) = (31, 34);
    let mut plan = Plan::new(width, depth, 0..=18);
    let cx = 15;
    // the courtyard, the mountain cleared over it
    plan.fill(0..=30, 0..=0, 0..=33, '%');
    plan.fill(0..=30, 1..=8, 0..=33, '.');
    // the curtain wall, worn, and its towers
    for (xs, zs) in [
        (0..=30, 0..=0),
        (0..=30, 33..=33),
        (0..=0, 0..=33),
        (30..=30, 0..=33),
    ] {
        plan.fill(xs.clone(), 0..=0, zs.clone(), 'W');
        plan.fill(xs, 1..=6, zs, '#');
    }
    for (x, z) in [(0, 0), (26, 0), (0, 29), (26, 29)] {
        plan.room(x..=x + 4, 0..=9, z..=z + 4, 'W', '.');
        plan.fill(x + 1..=x + 3, 0..=0, z + 1..=z + 3, 'x');
        for (dx, dz) in [
            (0, 0),
            (2, 0),
            (4, 0),
            (0, 2),
            (4, 2),
            (0, 4),
            (2, 4),
            (4, 4),
        ] {
            plan.set(x + dx, 10, z + dz, 'W');
        }
        // their doors onto the courtyard
        let (door_x, door_z) = (x + 2, if z == 0 { z + 4 } else { z });
        plan.fill(door_x..=door_x, 1..=2, door_z..=door_z, '.');
    }
    // the gatehouse
    plan.room(12..=18, 0..=8, 0..=3, 'W', '.');
    plan.fill(14..=16, 1..=4, 0..=3, '.');
    plan.fill(13..=17, 0..=0, 0..=3, 'x');
    for x in [12, 14, 16, 18] {
        plan.set(x, 9, 0, 'W');
        plan.set(x, 9, 3, 'W');
    }
    // the keep
    plan.room(8..=22, 0..=16, 14..=27, 'W', '.');
    for floor in [5, 10] {
        plan.fill(9..=21, floor..=floor, 15..=26, 'x');
    }
    plan.fill(9..=21, 0..=0, 15..=26, 'x');
    plan.fill(14..=16, 1..=3, 14..=14, '.');
    // windows on every floor
    for h in [2, 7, 13] {
        for z in [17, 20, 23] {
            plan.set(8, h, z, '.');
            plan.set(22, h, z, '.');
        }
    }
    // the battlements
    for x in 8..=22 {
        for z in [14, 27] {
            if x % 2 == 0 {
                plan.set(x, 17, z, 'W');
            }
        }
    }
    for z in 14..=27 {
        for x in [8, 22] {
            if z % 2 == 0 {
                plan.set(x, 17, z, 'W');
            }
        }
    }
    // the ladder, up the corner through both floors
    plan.fill(9..=9, 1..=10, 26..=26, 'X');
    // the guard hall
    for (x, z) in [(11, 17), (19, 17), (11, 24), (19, 24)] {
        plan.fill(x..=x, 1..=4, z..=z, 'z');
    }
    for (x, z) in [(13, 20), (17, 20), (15, 23)] {
        plan.set(x, 1, z, 'g');
    }
    for (x, z, c) in [(21, 15, 'C'), (21, 16, 'A'), (21, 26, 'A'), (12, 26, 'C')] {
        plan.set(x, 1, z, c);
    }
    plan.set(15, 1, 15, 'L');
    // the barracks
    for z in [16, 19, 22] {
        plan.set(20, 6, z, 'H');
        plan.set(21, 6, z, 'H');
    }
    for (x, z) in [(13, 18), (16, 23)] {
        plan.set(x, 6, z, 'r');
    }
    plan.set(18, 6, 21, 'g');
    for (x, z, c) in [(10, 15, 'C'), (21, 26, 'C'), (11, 15, 'A')] {
        plan.set(x, 6, z, c);
    }
    plan.set(20, 6, 15, 'L');
    // the hall of the Iron Castellan
    for (x, z) in [(11, 17), (19, 17), (11, 22), (19, 22)] {
        plan.fill(x..=x, 11..=15, z..=z, 'z');
    }
    for (x, z) in [(12, 19), (18, 19), (15, 24)] {
        plan.set(x, 15, z, 'i');
    }
    plan.set(cx, 11, 20, 'G');
    // the vault behind it, of wardstone, on a buttress
    plan.fill(11..=19, 1..=9, 28..=32, 'W');
    plan.room(11..=19, 10..=16, 27..=32, 'Q', 'Q');
    plan.fill(12..=18, 11..=13, 29..=31, '.');
    plan.fill(cx..=cx, 11..=12, 28..=28, '.');
    plan.set(cx, 11, 27, 'V');
    plan.set(cx, 12, 27, 'v');
    // the niche of the offering, a gold block over it
    plan.set(cx + 1, 11, 27, 'p');
    plan.set(cx + 1, 13, 27, 'D');
    // within, a lever beside the door
    plan.set(cx - 1, 12, 28, 'k');
    for x in [12, 15, 18] {
        plan.set(x, 11, 31, 'Z');
    }
    plan.set(cx, 14, 30, 'i');
    // the courtyard's guards
    for (x, z) in [(5, 10), (25, 10), (6, 24)] {
        plan.set(x, 1, z, 'b');
    }
    // a well of the garrison and a cart of its stores
    plan.fill(4..=6, 0..=1, 15..=17, 'W');
    plan.set(5, 1, 16, 'w');
    plan.set(5, 0, 16, 'w');
    plan.set(24, 1, 6, 'A');
    plan.set(25, 1, 6, 'C');
    plan.into_blueprint(cx)
}

/// A city sunk on the sea floor: flooded houses round a plaza whose mosaic is pink, an avenue
/// of columns, and a dome of glass that keeps its air, entered from below by a flooded passage
/// through its podium: the Tidecaller's hall, and the wall of the four levers before its vault.
fn city() -> Blueprint {
    let (width, depth) = (41, 41);
    let mut plan = Plan::new(width, depth, -1..=13);
    let cx = 20;
    // the platform, the paving, and the sea over them
    plan.fill(0..=40, -1..=-1, 0..=40, 'W');
    plan.fill(0..=40, 0..=0, 0..=40, 'm');
    plan.fill(0..=40, 1..=13, 0..=40, 'w');
    for x in (0..=40).step_by(4) {
        plan.fill(x..=x, 0..=0, 0..=40, 'f');
    }
    // the mosaic of the plaza: a pink star
    for d in 0..=3 {
        for (dx, dz) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
            plan.set(cx + dx, 0, 10 + dz, 'q');
        }
    }
    for (dx, dz) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
        plan.set(cx + dx, 0, 10 + dz, 'e');
    }
    // the avenue of columns, broken
    for (i, z) in [3, 7, 13].into_iter().enumerate() {
        for x in [15, 25] {
            plan.fill(x..=x, 1..=3 + i as i32, z..=z, 'R');
        }
    }
    // the houses, flooded, roofs fallen in places
    for (x, z) in [(2, 2), (32, 2), (2, 17), (32, 17), (2, 31), (32, 31)] {
        plan.room(x..=x + 6, 0..=5, z..=z + 6, 'e', 'w');
        plan.fill(x + 1..=x + 5, 0..=0, z + 1..=z + 5, 'm');
        let door = if x < cx { x + 6 } else { x };
        plan.fill(door..=door, 1..=2, z + 3..=z + 3, 'w');
        for (dx, dz) in [(1, 1), (5, 4), (2, 5), (4, 2)] {
            plan.set(x + dx, 5, z + dz, 'w');
        }
        plan.set(x + 1, 4, z + 1, 'i');
        plan.set(x + 3, 1, z + 5, 'C');
    }
    // the podium of the dome, and the passage under it
    plan.fill(11..=29, 0..=3, 17..=35, 'm');
    plan.fill(19..=21, 1..=2, 17..=22, 'w');
    plan.fill(19..=21, 3..=4, 20..=22, 'w');
    // the dome: glass ribbed with cyan, its air inside
    let centre = (cx, 4, 26);
    for h in 4..=13 {
        for z in 17..=35 {
            for x in 11..=29 {
                let (dx, dy, dz) = (x - centre.0, h - centre.1, z - centre.2);
                let r = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
                if r < 7.5 && h > 4 {
                    plan.set(x, h, z, '.');
                } else if r < 9.2 && h > 4 {
                    plan.set(x, h, z, if dx == 0 || dz == 0 { 'e' } else { 'n' });
                } else if r < 9.2 {
                    plan.set(x, h, z, 'm');
                }
            }
        }
    }
    // the moon pool: the passage comes up through the floor
    plan.fill(19..=21, 3..=4, 20..=22, 'w');
    for (x, z) in [(15, 23), (25, 23), (15, 29), (25, 29), (20, 19)] {
        plan.set(x, 4, z, 'i');
    }
    plan.set(cx, 5, 27, 'G');
    for (x, z) in [(15, 26), (25, 26)] {
        plan.set(x, 5, z, '&');
    }
    // the vault, of wardstone, at the back of the dome
    plan.fill(15..=25, 4..=9, 32..=33, 'Q');
    plan.room(15..=25, 4..=9, 32..=37, 'Q', 'Q');
    plan.fill(16..=24, 5..=7, 34..=36, '.');
    lever_wall(
        &mut plan,
        (cx, 4, 32),
        [16, 18, 22, 24],
        1,
        ['f', 'q', 'e', 'y'],
        'F',
    );
    for x in [16, 20, 24] {
        plan.set(x, 5, 36, 'Z');
    }
    plan.set(cx, 8, 35, 'i');
    plan.into_blueprint(cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_great_plans_have_their_guardian_their_vault_and_their_puzzle() {
        for kind in DungeonKind::GREAT {
            let plan = blueprint(kind);
            let count = |c: char| {
                plan.layers
                    .iter()
                    .flat_map(|layer| layer.iter())
                    .map(|row| row.chars().filter(|&x| x == c).count())
                    .sum::<usize>()
            };
            assert_eq!(count('G'), 1, "{kind:?}");
            assert_eq!((count('V'), count('v')), (1, 1), "{kind:?}");
            assert!(count('Z') >= 3, "{kind:?}");
            assert!(count('Q') > 100, "{kind:?}");
            assert_eq!(count('k'), 1, "{kind:?}: a lever inside the vault");
            match kind {
                DungeonKind::Fortress => assert_eq!(count('p'), 1),
                _ => assert_eq!(count('K'), 4, "{kind:?}"),
            }
            // the rows are as wide as each other
            let (width, depth) = plan.size();
            for layer in plan.layers {
                assert_eq!(layer.len() as i32, depth);
                assert!(layer.iter().all(|row| row.len() as i32 == width));
            }
        }
    }
}
