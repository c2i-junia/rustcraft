//! The École de l'Élan, on The Maze's islet.
//!
//! The Maze's islet grows a terrace towards its right (`terrace_rim`), beside its frame: the
//! terrace holds the École de l'Élan of The Skyway (whose own islet is further round the ring), a
//! free training path with no clock: one station
//! per move of the Skyway (`Station`), each with its sign and an easy target, a gold block. The
//! stations of the ice axes, the grapple and the wings hand their gear (`gear_at`), lent with
//! the accessories of the body the other stations need (`loadout`), the accessory slots locked
//! until the player leaves the École (`in_ecole`). Everything is in the frame
//! of The Maze's islet, `(along, across)` from its centre and `h` over its top.

use super::{Cell, FRAME_ALONG, ISLETS, MAGENTA};

/// The slot of the islet the École stands on: The Maze's.
pub const ECOLE_SLOT: usize = 2;

/// The terrace: within `TERRACE_RADIUS` of the segment from `(TERRACE_ALONG, TERRACE_FROM)` to
/// `(TERRACE_ALONG, TERRACE_TO)`, cut straight on its front at `TERRACE_FRONT`, clear of the
/// flights of the islet's pads.
const TERRACE_ALONG: i32 = 4;
const TERRACE_FROM: i32 = 14;
const TERRACE_TO: i32 = 28;
const TERRACE_RADIUS: f32 = 13.0;
const TERRACE_FRONT: i32 = -6;

/// How far within the terrace's edge the cell `(along, across)` of The Maze's islet is: negative
/// off it.
pub(crate) fn terrace_rim(along: i32, across: i32) -> f32 {
    let nearest = across.clamp(TERRACE_FROM, TERRACE_TO);
    let (da, dc) = ((along - TERRACE_ALONG) as f32, (across - nearest) as f32);
    let rim = TERRACE_RADIUS - (da * da + dc * dc).sqrt();
    rim.min((along - TERRACE_FRONT) as f32 + 0.5)
}

/// A piece of gear a station hands, taken back when the player leaves the École.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gear {
    /// The ice axes, worn in a passive slot.
    IceAxes,
    /// The chain grapple, worn in the active slot.
    Grapple,
    /// The wings, worn on the back.
    Wings,
}

impl Gear {
    pub const ALL: [Gear; 3] = [Gear::IceAxes, Gear::Grapple, Gear::Wings];

    /// The item, as the content names it.
    pub fn item(self) -> &'static str {
        match self {
            Gear::IceAxes => "ice_axe",
            Gear::Grapple => "chain_grapple",
            Gear::Wings => "elytra",
        }
    }

    /// Its bit in a set of gear.
    pub fn bit(self) -> u8 {
        match self {
            Gear::IceAxes => 1,
            Gear::Grapple => 2,
            Gear::Wings => 4,
        }
    }
}

/// The accessories of the body the École lends every visitor, for the moves its first stations
/// teach (`Station::Slide`, `Mantle`, `Roll`, `Kick`), by their names in the content: the
/// knee pads last, whose passive slot the ice axes take.
pub const BODY: [&str; 4] = ["slide_greaves", "grip_gloves", "crampon_soles", "knee_pads"];

/// What the École lends a visitor whose stations handed the gear of `gear` (a bit each,
/// `Gear::bit`), its accessory slots locked until it leaves: that gear, then the accessories of
/// the body (`BODY`), the ice axes in place of the knee pads, four passive ones at most.
pub fn loadout(gear: u8) -> Vec<&'static str> {
    let handed = Gear::ALL
        .into_iter()
        .filter(|piece| gear & piece.bit() != 0);
    let body = if gear & Gear::IceAxes.bit() != 0 {
        &BODY[..3]
    } else {
        &BODY
    };
    handed.map(Gear::item).chain(body.iter().copied()).collect()
}

/// A station of the École: a move of the Skyway, its sign and its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    /// A trench of four to clear with a jump out of a slide.
    Slide,
    /// A wall of two to run into and climb.
    Mantle,
    /// A drop of five off the belvedere, rolled.
    Roll,
    /// A chimney of four, climbed with a kick off its walls.
    Kick,
    /// A wall of ice, climbed with the axes it hands.
    IceWall,
    /// An anchor over a trench, swung across with the grapple it hands.
    Grapple,
    /// A bounce mushroom up onto the belvedere.
    Bounce,
    /// A zipline from the belvedere down over the terrace, by a path back.
    Zipline,
    /// A glide off a small tower, with the wings it hands.
    Glide,
}

impl Station {
    pub const ALL: [Station; 9] = [
        Station::Slide,
        Station::Mantle,
        Station::Roll,
        Station::Kick,
        Station::IceWall,
        Station::Grapple,
        Station::Bounce,
        Station::Zipline,
        Station::Glide,
    ];

    /// Its id: its sign's key in `assets/lang/*.ron` is `lobby.ecole.<id>`, and its hint's
    /// `lobby.ecole.<id>_hint`.
    pub fn id(self) -> &'static str {
        match self {
            Station::Slide => "slide",
            Station::Mantle => "mantle",
            Station::Roll => "roll",
            Station::Kick => "kick",
            Station::IceWall => "ice_wall",
            Station::Grapple => "grapple",
            Station::Bounce => "bounce",
            Station::Zipline => "zipline",
            Station::Glide => "glide",
        }
    }

    /// The gear it hands, and the box of feet cells `(along, across, h)` it hands it in.
    pub fn hands(self) -> Option<(Gear, [(i32, i32); 3])> {
        match self {
            Station::IceWall => Some((Gear::IceAxes, [(9, 14), (30, 32), (1, 2)])),
            Station::Grapple => Some((Gear::Grapple, [(-6, -2), (34, 36), (1, 2)])),
            Station::Glide => Some((Gear::Wings, [(3, 8), (35, 37), (7, 8)])),
            _ => None,
        }
    }

    /// Where its sign floats, `(along, across, h)`.
    fn sign(self) -> (f32, f32, f32) {
        match self {
            Station::Slide => (6.5, 16.0, 3.0),
            Station::Mantle => (6.5, 25.5, 4.5),
            Station::Roll => (8.5, 20.0, 3.0),
            Station::Kick => (9.5, 27.5, 6.0),
            Station::IceWall => (9.0, 33.0, 8.5),
            Station::Grapple => (-4.0, 35.0, 3.5),
            Station::Bounce => (12.0, 24.0, 3.5),
            Station::Zipline => (12.0, 14.0, 3.0),
            Station::Glide => (5.5, 36.5, 10.0),
        }
    }

    /// Its target: the gold block its move reaches, `(along, across, h)`.
    fn target(self) -> (i32, i32, i32) {
        match self {
            Station::Slide => (6, 21, 0),
            Station::Mantle => (6, 25, 2),
            Station::Roll => (9, 20, 0),
            Station::Kick => (13, 27, 4),
            Station::IceWall => (11, 34, 6),
            Station::Grapple => (-4, 28, 0),
            Station::Bounce => (11, 20, 5),
            Station::Zipline => (12, 7, 0),
            Station::Glide => (6, 23, 0),
        }
    }

    /// Where its sign floats, in the world.
    pub fn sign_at(self) -> [f32; 3] {
        let (along, across, h) = self.sign();
        ISLETS[ECOLE_SLOT].point(along, across, h)
    }

    /// Its target's gold block, in the world.
    pub fn target_cell(self) -> [i32; 3] {
        let (along, across, h) = self.target();
        to_world(along, across, h)
    }
}

/// The cell `(along, across)` of The Maze's islet, `h` over its top, in the world.
fn to_world(along: i32, across: i32, h: i32) -> [i32; 3] {
    let islet = &ISLETS[ECOLE_SLOT];
    let (x, z) = islet.world(along, across);
    [x, islet.top() + h, z]
}

/// The cell of feet at `feet` in the frame of The Maze's islet, `(along, across, h)`.
fn to_local(feet: [f32; 3]) -> (i32, i32, i32) {
    let islet = &ISLETS[ECOLE_SLOT];
    let (x, y, z) = super::cell_of(feet);
    let (along, across) = islet.local(x, z);
    (along, across, y - islet.top())
}

/// How far across The Maze's islet the front of the terrace stops being the École's: past it
/// the École comes up to the terrace's front, short of it only behind the line of the frames.
const ECOLE_FRONT_ACROSS: i32 = 27;

/// Whether feet at `feet` are in the École: over the terrace behind the line of The Maze's frame
/// or past `ECOLE_FRONT_ACROSS`, not on the front of the terrace by the frame, from its trenches
/// up to over its tower.
pub fn in_ecole(feet: [f32; 3]) -> bool {
    let (along, across, h) = to_local(feet);
    terrace_rim(along, across) >= 0.0
        && (along >= FRAME_ALONG + 2 || across > ECOLE_FRONT_ACROSS)
        && (-3..=16).contains(&h)
}

/// The gear the station at feet at `feet` hands, if any.
pub fn gear_at(feet: [f32; 3]) -> Option<Gear> {
    let (along, across, h) = to_local(feet);
    Station::ALL.iter().find_map(|station| {
        let (gear, [a, c, height]) = station.hands()?;
        let holds = (a.0..=a.1).contains(&along)
            && (c.0..=c.1).contains(&across)
            && (height.0..=height.1).contains(&h);
        holds.then_some(gear)
    })
}

/// Where a player who falls off the École is put back: at its door, at the start of its path.
pub fn ecole_door() -> [f32; 3] {
    ISLETS[ECOLE_SLOT].point(6.0, 14.0, 0.0)
}

/// Where the sign of the École floats, over its door.
pub fn ecole_sign_at() -> [f32; 3] {
    ISLETS[ECOLE_SLOT].point(5.0, 12.0, 8.5)
}

/// The posts of the zipline of the École, the top one first: the gameplay strings it. Each tops
/// a mast of posts. The top one stands on the corner of the belvedere, its cable just over the
/// head of a player at its edge beside it, who catches it; the cable runs down over the terrace,
/// 13 blocks at about 17 degrees, past the tree and under the flight of the pads, to the bottom
/// one, which stops the rider a block or two over the station's gold.
pub fn zipline_posts() -> [[i32; 3]; 2] {
    [to_world(12, 19, 8), to_world(12, 6, 4)]
}

/// A box of the École's cells, `(along, across, h)` both ends included, and what fills it;
/// `Cell::Keep` digs.
struct Part {
    along: (i32, i32),
    across: (i32, i32),
    h: (i32, i32),
    cell: Cell,
}

const fn part(along: (i32, i32), across: (i32, i32), h: (i32, i32), cell: Cell) -> Part {
    Part {
        along,
        across,
        h,
        cell,
    }
}

/// The colour of the École: its trims, its rings and its tower's top.
const TRIM: Cell = Cell::Concrete(MAGENTA);

/// The parts of the École, the first that holds a cell giving it.
const PARTS: [Part; 32] = [
    // the targets, gold
    part((6, 6), (21, 21), (0, 0), Cell::Gold),
    part((6, 6), (25, 25), (2, 2), Cell::Gold),
    part((9, 9), (20, 20), (0, 0), Cell::Gold),
    part((13, 13), (27, 27), (4, 4), Cell::Gold),
    part((11, 11), (34, 34), (6, 6), Cell::Gold),
    part((-4, -4), (28, 28), (0, 0), Cell::Gold),
    part((11, 11), (20, 20), (5, 5), Cell::Gold),
    part((12, 12), (7, 7), (0, 0), Cell::Gold),
    part((6, 6), (23, 23), (0, 0), Cell::Gold),
    // the ring of the glide's landing
    part((5, 7), (22, 24), (0, 0), TRIM),
    // the slide: a trench of four, two deep, across the path
    part((5, 8), (17, 20), (-1, 0), Cell::Keep),
    part((5, 8), (17, 20), (-2, -2), Cell::ChiseledLimestone),
    // the mantle: a wall of two, trimmed
    part((5, 8), (25, 26), (2, 2), TRIM),
    part((5, 8), (25, 26), (1, 1), Cell::PolishedLimestone),
    // the glide: a small tower at the end of the path, a stair up its side, a parapet on its
    // back over the void
    part((3, 8), (38, 38), (7, 7), Cell::Fence),
    part((3, 8), (35, 38), (6, 6), TRIM),
    part((3, 8), (35, 38), (1, 5), Cell::PolishedLimestone),
    part((3, 4), (29, 34), (1, 1), Cell::PolishedLimestone),
    // the belvedere, the bounce's mushroom beside it, the masts of the zipline's posts and the
    // roll's drop
    part((12, 12), (19, 19), (6, 8), Cell::ZiplinePost),
    part((12, 12), (6, 6), (1, 4), Cell::ZiplinePost),
    part((10, 12), (19, 21), (5, 5), TRIM),
    part((10, 12), (19, 21), (1, 4), Cell::PolishedLimestone),
    part((10, 12), (23, 25), (0, 0), Cell::BounceCap),
    // the kick: a chimney of four, two wide, open on the path
    part((13, 14), (26, 29), (1, 4), Cell::PolishedLimestone),
    part((10, 12), (26, 26), (1, 4), Cell::PolishedLimestone),
    part((10, 12), (29, 29), (1, 4), Cell::PolishedLimestone),
    // the ice wall: six of ice on a core of stone, a parapet on its back
    part((10, 13), (35, 35), (7, 7), Cell::Fence),
    part((10, 13), (33, 33), (1, 6), Cell::Ice),
    part((10, 13), (34, 35), (1, 6), Cell::PolishedLimestone),
    // the grapple: an anchor, lit, over a trench of five, two deep
    part((-4, -4), (31, 31), (6, 6), Cell::IronBlock),
    part((-5, -3), (29, 33), (-1, 0), Cell::Keep),
    part((-5, -3), (29, 33), (-2, -2), Cell::ChiseledLimestone),
];

/// The lanterns beside the grapple's anchor, `(along, across, h)`.
const ANCHOR_LANTERNS: [(i32, i32, i32); 2] = [(-5, 31, 6), (-3, 31, 6)];

/// The École's cell at `(along, across)` of The Maze's islet and `h` over its top, if it has
/// one: its parts, its path, and the steps of its tower's stair.
pub(crate) fn ecole_cell(along: i32, across: i32, h: i32) -> Option<Cell> {
    if terrace_rim(along, across) < 0.0 {
        // nothing of the École off the terrace but its path, on the islet's
        return path_cell(along, across, h);
    }
    let held = |part: &&Part| {
        (part.along.0..=part.along.1).contains(&along)
            && (part.across.0..=part.across.1).contains(&across)
            && (part.h.0..=part.h.1).contains(&h)
    };
    if let Some(part) = PARTS.iter().find(held) {
        return Some(part.cell);
    }
    if ANCHOR_LANTERNS.contains(&(along, across, h)) {
        return Some(Cell::HangingLantern);
    }
    // the stair up to the tower: a step of one each block, from the path
    if (3..=4).contains(&along) && (30..=34).contains(&across) && (2..=across - 28).contains(&h) {
        return Some(Cell::PolishedLimestone);
    }
    path_cell(along, across, h)
}

/// The path of the École: from its door along the slide, the mantle and the glide's landing to
/// the tower, and back by the ice wall, the chimney and the belvedere, with a branch under the
/// zipline to its gold.
fn path_cell(along: i32, across: i32, h: i32) -> Option<Cell> {
    let on = (along == 6 && (9..=34).contains(&across))
        || (along == 9 && (15..=32).contains(&across))
        || (across == 15 && (6..=12).contains(&along))
        || (along == 12 && (8..=14).contains(&across));
    (h == 0 && on).then_some(Cell::PolishedLimestone)
}
