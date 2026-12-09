//! The Salle du Seuil and la Fenêtre: a dry hall on la Dalle (`SLAB_TOP`) around a hole through
//! it (`crate::window_centre`, `WINDOW_RADIUS`), whose rim the gravity crystals turn a player
//! round, from the hall's floor down the hole's side onto la Dalle's underside; its door, where
//! the drowned caves' dry passage ends (`crate::hall_door`); and the hall's stream, which falls
//! through the window to the lake.
//!
//! The hall is a dome carved in the gloomrock around la Fenêtre's centre `W`, 41 to 44 blocks
//! across its floor and 40 high, a superellipse in section (steep walls, a round vault), skinned
//! with 6 of rock. Twelve ribs of polished basalt run up its wall to the vault, a lantern at the
//! foot of each; teal crystals are set in the vault, and a chandelier of chains and lanterns
//! hangs over the window. Its door is a corridor 3 wide and 4 high out to `hall_door`.
//!
//! La Fenêtre is every column within `WINDOW_RADIUS` of `W` (`dx² + dz² < 30²`, between the
//! cells' centres), open from `SLAB_TOP` down to `SLAB_BOTTOM`: the engine's zone of the world's
//! gravity is that same column, so that no rock of the rim is in it and no air of the window out
//! of it. On a circle of cells that radius, the rim is flat for 15 cells across where it meets
//! the axes through `W`: there stand the four pivot bays, each facing ±x or ±z, with their
//! gravity crystals (`Bay`). Between them, eight basalt ribs line the hole's side, with teal
//! crystals set in it.
//!
//! The stream springs from a grotto in the hall's wall, at the diagonal through `W` farthest from
//! the door, runs across the floor in a channel cut in la Dalle, then out over the window on a
//! flume of hewn stone to a basin 12 blocks from `W`, whose floor is open: the fall, 5 by 5
//! round a core of light 3 by 3 that shows through its water, a ribbon of light seen from the
//! forest, drops from it all the way to the lake (`LAKE_TOP`), laid at rest
//! (`crate::water_level`).

use std::f32::consts::{FRAC_PI_4, TAU};

use crate::leaning::{span_at, Planted, Planter, Span};
use crate::noise::Circle;
use crate::site::{draw, mix};
use crate::{
    hall_door, window_centre, Cell, Column, Material, Pull, Shape, HALL_DOOR_DISTANCE, HALL_RADIUS,
    LAKE_TOP, SLAB_BOTTOM, SLAB_TOP, WINDOW_RADIUS,
};

/// The hall's first row of air, over la Dalle's top.
const FLOOR: i32 = SLAB_TOP + 1;
/// How high the dome rises over its floor, and the exponent of its superellipse.
const HIGH: f32 = 40.0;
const PROFILE: f32 = 2.6;
/// The dome's radius at its floor: `HALL_RADIUS` less up to 3, by a noise around `W`.
const WAVER: f32 = 1.5;
const HALL_NOISE: (u64, usize) = (0x5EE1_0001, 11);
/// How thick the rock around the hall is, and the reach of the hall's columns from `W`.
const SHELL: f32 = 6.0;
const REACH: f32 = HALL_RADIUS as f32 + SHELL + 4.0;
/// The ribs up the dome's wall: how many, how deep from its face and how wide.
const RIBS: usize = 12;
const RIB_DEPTH: f32 = 1.6;
const RIB_HALF: f32 = 1.1;
/// The vault's crystals: one in so many cells of its face, over this height above the floor.
const VAULT_CRYSTAL_ONE_IN: u64 = 35;
const VAULT_FROM: f32 = 14.0;
/// The chandelier over the window: its chains' radius around `W`, how many, and the row of
/// their lanterns.
const CHANDELIER: (f32, usize) = (6.0, 6);
const CHANDELIER_LOW: i32 = FLOOR + 24;
/// The door: its corridor's half width, its rows of air (the last one only along its middle),
/// and the frame of hewn stone round its mouth in the hall's wall.
const DOOR_HALF: f32 = 1.5;
const DOOR_ROWS: i32 = 4;
const DOOR_FRAME: f32 = 2.6;
/// The stream: its fall's centre from `W`, the half width of its channel and of its flume, the
/// flume's thickness at the basin and at the rim, the grotto's depth into the wall and rows.
const FALL_OUT: f32 = 12.0;
const CHANNEL_HALF: f32 = 1.5;
const FLUME_HALF: f32 = 4.0;
/// The fall's half width, and its core's.
const FALL_HALF: i32 = 2;
const CORE_HALF: i32 = 1;
const PARAPET: f32 = 2.2;
const FLUME_THICK: (f32, f32) = (3.0, 9.0);
const GROTTO_IN: f32 = 3.0;
const GROTTO_ROWS: i32 = 3;
/// The hole's ribs: 2 in each quarter between the bays, at these angles from the nearest axis;
/// how deep they stand out of the side and how wide.
const SIDE_RIBS: [f32; 2] = [0.589, 0.982];
const SIDE_RIB_DEPTH: f32 = 2.2;
const SIDE_RIB_HALF: f32 = 1.1;
/// The teal crystals set in the hole's side: one in so many cells of it, out of the bays.
const SIDE_CRYSTAL_ONE_IN: u64 = 18;
/// How far, in angle from its axis, a bay keeps the hole's side bare.
const BAY_ANGLE: f32 = 0.33;
/// A bay: its flat rim is the cells `|s| <= BAY_HALF` across it; the crystals on its side stand
/// at `s` = ±4, on the rows `SIDE_ROWS`, and those under la Dalle at `s` = ±4 one cell out of
/// the rim, on the row under it. Their fields (9 by 9 across, 4 deep) cover the side from
/// `SLAB_TOP` down to `SLAB_BOTTOM` and la Dalle's underside 3 deep from the rim out to 35, for
/// `|s| <= 8`.
pub(crate) const BAY_HALF: i32 = 7;
pub(crate) const CRYSTAL_ACROSS: [i32; 2] = [-4, 4];
pub(crate) const SIDE_ROWS: [i32; 2] = [SLAB_TOP - 4, SLAB_BOTTOM + 4];
/// The rim's coping of polished basalt, out to this distance from `W`.
const COPING: f32 = 33.0;
/// The ranks of the planted cells.
const LIGHT: u8 = 2;
const CHAIN: u8 = 1;
/// The key of the module's hashes, and their salts.
const KEY: u64 = 0x5345_5549_4C21_2121;
const VAULT_SALT: u64 = 1;
const SIDE_SALT: u64 = 2;

/// The plan of the module, drawn once for the shape (`Shape::threshold`).
#[derive(Default)]
pub(crate) struct ThresholdPlan {
    hall: Option<Hall>,
}

/// The hall and the window of a shape.
pub(crate) struct Hall {
    key: u64,
    /// La Fenêtre's centre column.
    pub(crate) w: (i32, i32),
    /// The door's column, and the unit vector from `W` toward it.
    #[cfg_attr(not(test), allow(dead_code))]
    door: (i32, i32),
    toward_door: (f32, f32),
    /// The dome's radius around `W`.
    radius: Circle,
    /// The angles of the ribs, from `W`.
    ribs: [f32; RIBS],
    /// The stream: the unit vector from `W` along it, its fall's centre column, and how far from
    /// `W` its spring is.
    along: (f32, f32),
    pub(crate) fall: (i32, i32),
    spring: f32,
    /// The bays, one per axis.
    pub(crate) bays: [Bay; 4],
    /// The lanterns, the chandelier and the crystals.
    planted: Option<Planted>,
}

/// A pivot bay of la Fenêtre's rim, facing out along an axis: its flat side is the cells
/// `W + WINDOW_RADIUS * out + s * across`, `|s| <= BAY_HALF`, from `SLAB_TOP` to `SLAB_BOTTOM`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bay {
    /// The axis from `W` out through the bay, and the one across it.
    pub(crate) out: (i32, i32),
    pub(crate) across: (i32, i32),
    /// The way its side's crystals pull: out, toward the side.
    pub(crate) pull: Pull,
}

impl Bay {
    /// The column `along` from `W` out through the bay and `s` across it.
    pub(crate) fn at(&self, w: (i32, i32), along: i32, s: i32) -> (i32, i32) {
        (
            w.0 + along * self.out.0 + s * self.across.0,
            w.1 + along * self.out.1 + s * self.across.1,
        )
    }

    /// Its gravity crystals: their cells and pulls, those on its side then those under la Dalle.
    pub(crate) fn crystals(&self, w: (i32, i32)) -> Vec<([i32; 3], Pull)> {
        let r = WINDOW_RADIUS;
        let mut crystals = Vec::new();
        for y in SIDE_ROWS {
            for s in CRYSTAL_ACROSS {
                let (x, z) = self.at(w, r - 1, s);
                crystals.push(([x, y, z], self.pull));
            }
        }
        for s in CRYSTAL_ACROSS {
            let (x, z) = self.at(w, r + 1, s);
            crystals.push(([x, SLAB_BOTTOM - 1, z], Pull::Up));
        }
        crystals
    }
}

/// The four bays: east, west, south and north of `W`.
const BAYS: [Bay; 4] = [
    Bay {
        out: (1, 0),
        across: (0, 1),
        pull: Pull::East,
    },
    Bay {
        out: (-1, 0),
        across: (0, 1),
        pull: Pull::West,
    },
    Bay {
        out: (0, 1),
        across: (1, 0),
        pull: Pull::South,
    },
    Bay {
        out: (0, -1),
        across: (1, 0),
        pull: Pull::North,
    },
];

/// A hash of the cell `(x, y, z)` from the hall's key.
fn hash(key: u64, salt: u64, x: i32, y: i32, z: i32) -> u64 {
    let column = u64::from(x as u32) << 32 | u64::from(z as u32);
    mix(key ^ mix(salt ^ mix(column ^ mix(u64::from(y as u32)))))
}

/// The angular gap between two angles, in `[0, PI]`.
fn gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(shape: &Shape) -> ThresholdPlan {
    let site = &shape.site;
    let w = window_centre(site);
    let door = hall_door(site);
    let (dx, dz) = ((door.0 - w.0) as f32, (door.1 - w.1) as f32);
    let length = dx.hypot(dz).max(1.0);
    let toward_door = (dx / length, dz / length);
    let door_angle = dz.atan2(dx);
    // the stream at the diagonal farthest from the door, between two bays
    let stream_angle = (0..4)
        .map(|k| FRAC_PI_4 + k as f32 * TAU / 4.0)
        .max_by(|&a, &b| gap(a, door_angle).total_cmp(&gap(b, door_angle)))
        .expect("four diagonals");
    let along = (stream_angle.cos(), stream_angle.sin());
    let fall = (
        w.0 + (FALL_OUT * along.0).round() as i32,
        w.1 + (FALL_OUT * along.1).round() as i32,
    );
    let radius = Circle::new(site, HALL_NOISE.0, HALL_NOISE.1);
    // the stream between two ribs
    let ribs = std::array::from_fn(|k| stream_angle + TAU / 24.0 + k as f32 * TAU / RIBS as f32);
    let key = draw(site, KEY);
    let mut hall = Hall {
        key,
        w,
        door,
        toward_door,
        radius,
        ribs,
        along,
        fall,
        spring: 0.0,
        bays: BAYS,
        planted: None,
    };
    hall.spring = floor_radius(&hall, stream_angle) + GROTTO_IN;
    hall.planted = plant(&hall, door_angle);
    ThresholdPlan { hall: Some(hall) }
}

/// The dome's radius at its floor, at the angle `angle` from `W`.
fn floor_radius(hall: &Hall, angle: f32) -> f32 {
    HALL_RADIUS as f32 - WAVER + WAVER * hall.radius.at(angle)
}

/// Whether the column `(x, z)` is within `half` of the door's line, out from `W`.
fn on_door_line(hall: &Hall, x: i32, z: i32, half: f32) -> bool {
    let (dx, dz) = ((x - hall.w.0) as f32, (z - hall.w.1) as f32);
    let (ux, uz) = hall.toward_door;
    dx * ux + dz * uz > 0.0 && (dx * uz - dz * ux).abs() <= half
}

/// The lanterns at the ribs' feet (out of the door's way), the chandelier over the window, the
/// gravity crystals of the bays and the teal crystals flanking them.
fn plant(hall: &Hall, door_angle: f32) -> Option<Planted> {
    let mut planter = Planter::default();
    let (wx, wz) = hall.w;
    for &angle in &hall.ribs {
        let r = floor_radius(hall, angle) - 2.5;
        if gap(angle, door_angle) * r < 8.0 {
            continue;
        }
        let (x, z) = (
            wx + (r * angle.cos()).round() as i32,
            wz + (r * angle.sin()).round() as i32,
        );
        planter.put(x, FLOOR, z, LIGHT, Material::Lantern);
    }
    let (ring, chains) = CHANDELIER;
    for k in 0..chains {
        let angle = k as f32 * TAU / chains as f32;
        let (x, z) = (
            wx + (ring * angle.cos()).round() as i32,
            wz + (ring * angle.sin()).round() as i32,
        );
        let d = ((x - wx) as f32).hypot((z - wz) as f32);
        let top = (CHANDELIER_LOW..)
            .take_while(|&y| dome(hall, d, angle, y, 0.0))
            .last()
            .unwrap_or(CHANDELIER_LOW);
        planter.put_run(x, z, (CHANDELIER_LOW + 1, top), CHAIN, Material::Chain);
        planter.put(x, CHANDELIER_LOW, z, LIGHT, Material::Lantern);
    }
    for bay in &hall.bays {
        for ([x, y, z], pull) in bay.crystals(hall.w) {
            planter.put(x, y, z, LIGHT, Material::GravityCrystal(pull));
        }
        // the teal crystals flanking the bay on the rim, as the caves mark their way
        let flank = BAY_HALF + 2;
        for s in [-flank - 1, -flank, flank, flank + 1] {
            for along in [WINDOW_RADIUS, WINDOW_RADIUS + 1] {
                let (x, z) = bay.at(hall.w, along, s);
                if !on_door_line(hall, x, z, DOOR_HALF + 2.0) {
                    planter.put_run(x, z, (FLOOR, FLOOR + 2), LIGHT, Material::CrystalTeal);
                }
            }
        }
    }
    planter.planted()
}

/// Whether the cell at `d` from `W`, at the angle `angle` from it, on the row `y`, is in the hall's
/// dome grown by `grow` all round (its air for 0, its skin for `SHELL`).
fn dome(hall: &Hall, d: f32, angle: f32, y: i32, grow: f32) -> bool {
    let h = (y - FLOOR) as f32 + 0.5;
    if h < 0.0 {
        return false;
    }
    let (radius, high) = (floor_radius(hall, angle) + grow, HIGH + grow);
    if h >= high {
        return false;
    }
    let reach = radius * (1.0 - (h / high).powf(PROFILE)).powf(1.0 / PROFILE);
    d < reach
}

/// What the hall and the window put in a column, worked out once (`Column::threshold`).
#[derive(Debug, Default)]
pub(crate) struct ThresholdColumn {
    /// Within reach of the hall: else nothing of this module is in the column.
    near: bool,
    /// Its distance and angle from `W`, and whether it is in la Fenêtre.
    d: f32,
    angle: f32,
    window: bool,
    /// In the fall, and in its core.
    fall: bool,
    core: bool,
    /// Its distance to the stream's line, from the fall to the spring, and how far along it from
    /// `W`: none out of the flume's half width.
    stream: Option<(f32, f32)>,
    /// How far along the door's corridor from `W` and how far across it, near it.
    door: Option<(f32, f32)>,
    /// On a rib of the hole's side, or in a bay (out of reach of the side's crystals).
    side_rib: bool,
    bay: bool,
    /// What is planted in the column.
    spans: Vec<Span>,
}

impl ThresholdColumn {
    fn new(hall: &Hall, x: i32, z: i32) -> Self {
        let (dx, dz) = ((x - hall.w.0) as f32, (z - hall.w.1) as f32);
        let d = dx.hypot(dz);
        if d > REACH {
            return Self::default();
        }
        let angle = dz.atan2(dx);
        let window = (x - hall.w.0).pow(2) + (z - hall.w.1).pow(2) < WINDOW_RADIUS.pow(2);
        let off = ((x - hall.fall.0).abs(), (z - hall.fall.1).abs());
        let fall = off.0 <= FALL_HALF && off.1 <= FALL_HALF;
        let core = off.0 <= CORE_HALF && off.1 <= CORE_HALF;
        // the stream's line, from the fall's centre to the spring
        let (ax, az) = hall.along;
        let t = dx * ax + dz * az;
        let from = FALL_OUT;
        let on = t.clamp(from, hall.spring);
        let across = (dx - on * ax).hypot(dz - on * az);
        let stream = (across <= FLUME_HALF).then_some((across, t));
        let (ux, uz) = hall.toward_door;
        let along_door = dx * ux + dz * uz;
        let across_door = (dx * uz - dz * ux).abs();
        let door = (along_door > 0.0 && across_door <= DOOR_HALF + SHELL)
            .then_some((along_door, across_door));
        // the nearest axis through `W`
        let off_axis = (angle.rem_euclid(TAU / 4.0)).min(TAU / 4.0 - angle.rem_euclid(TAU / 4.0));
        let bay = off_axis < BAY_ANGLE;
        let side_rib =
            !bay && SIDE_RIBS.iter().any(|&a| {
                let rib = angle - angle.rem_euclid(TAU / 4.0) + a;
                gap(angle, rib) * d < SIDE_RIB_HALF
            }) && stream.is_none_or(|(across, _)| across > FLUME_HALF);
        let spans = hall
            .planted
            .as_ref()
            .and_then(|p| p.hits(x, z))
            .map(<[Span]>::to_vec)
            .unwrap_or_default();
        Self {
            near: true,
            d,
            angle,
            window,
            fall,
            core,
            stream,
            door,
            side_rib,
            bay,
            spans,
        }
    }
}

/// The hall and window of a shape, if planned.
pub(crate) fn hall(shape: &Shape) -> Option<&Hall> {
    shape.threshold.hall.as_ref()
}

/// The cell of the hall or the window at `y` (any y under `FLOOR_Y`), if they put one there:
/// asked before the caves and the forest.
pub(crate) fn threshold_cell(column: &Column, y: i32) -> Option<Cell> {
    let hall = hall(column.shape)?;
    let c = column
        .threshold
        .get_or_init(|| ThresholdColumn::new(hall, column.x, column.z));
    if !c.near {
        return None;
    }
    // the fall, from the basin down to the lake, round a core of light that shows through its
    // water from the forest and the lake: a ribbon of light
    if c.fall && y > LAKE_TOP && y <= SLAB_TOP {
        return Some(Cell::Put(if y == SLAB_TOP {
            Material::Water
        } else if c.core {
            Material::LakeLight
        } else {
            Material::Falls
        }));
    }
    // the crystals, lanterns and chains planted
    if let Some(material) = span_at(&c.spans, y).and_then(|s| s.what) {
        return Some(Cell::Put(material));
    }
    if y < SLAB_BOTTOM || y > FLOOR + HIGH as i32 + SHELL as i32 {
        return None;
    }
    if y <= SLAB_TOP {
        window_cell(hall, c, column, y)
    } else {
        hall_cell(hall, c, column, y)
    }
}

/// La Dalle round the window, from `SLAB_BOTTOM` to `SLAB_TOP`: the hole, its flume, its ribs and
/// crystals, the channel and the rim's coping; la Dalle's rock elsewhere is the forest's.
fn window_cell(hall: &Hall, c: &ThresholdColumn, column: &Column, y: i32) -> Option<Cell> {
    use Material::*;
    if let Some((across, t)) = c.stream {
        if y == SLAB_TOP && across <= CHANNEL_HALF && t <= hall.spring {
            return Some(Cell::Put(Water));
        }
        if c.window {
            let share = ((t - FALL_OUT) / (WINDOW_RADIUS as f32 - FALL_OUT)).clamp(0.0, 1.0);
            let (thin, thick) = FLUME_THICK;
            let depth = (thin + (thick - thin) * share * share).round() as i32;
            if y > SLAB_TOP - depth {
                return Some(Cell::Put(HewnStone));
            }
        }
    }
    if c.window {
        if c.side_rib && c.d >= WINDOW_RADIUS as f32 - SIDE_RIB_DEPTH {
            return Some(Cell::Put(Basalt));
        }
        return Some(Cell::Air);
    }
    // the rock of the rim: its coping, and the crystals set in its side
    if y == SLAB_TOP && c.d < COPING {
        return Some(Cell::Put(if c.bay { HewnStone } else { PolishedBasalt }));
    }
    if !c.bay
        && !c.side_rib
        && c.d < WINDOW_RADIUS as f32 + 1.0
        && y < SLAB_TOP - 1
        && y > SLAB_BOTTOM + 1
        && hash(hall.key, SIDE_SALT, column.x, y, column.z).is_multiple_of(SIDE_CRYSTAL_ONE_IN)
    {
        return Some(Cell::Put(CrystalTeal));
    }
    None
}

/// The hall over la Dalle: its door, its spring's grotto, its dome with its ribs and crystals,
/// its skin, and the flume's parapet.
fn hall_cell(hall: &Hall, c: &ThresholdColumn, column: &Column, y: i32) -> Option<Cell> {
    use Material::*;
    let h = y - FLOOR;
    // the door's corridor, out to the door's column and its skin round it
    if let Some((along, across)) = c.door {
        let end = HALL_DOOR_DISTANCE + 0.5;
        // past the door the drowned caves' dry passage comes in: no skin of the hall's there
        if along > end && across <= DOOR_HALF + 0.5 && h <= DOOR_ROWS {
            return None;
        }
        if along <= end {
            let arch = if across <= 0.6 {
                DOOR_ROWS
            } else {
                DOOR_ROWS - 1
            };
            if across <= DOOR_HALF && h <= arch && along > HALL_RADIUS as f32 - 12.0 {
                return Some(Cell::Air);
            }
            let mouth = floor_radius(hall, c.angle);
            if across <= DOOR_FRAME
                && h <= DOOR_ROWS + 1
                && (along - mouth).abs() <= 1.0
                && !dome(hall, c.d, c.angle, y, 0.0)
            {
                return Some(Cell::Put(HewnStone));
            }
            if across <= DOOR_HALF + SHELL
                && h <= DOOR_ROWS + SHELL as i32
                && along > 30.0
                && !dome(hall, c.d, c.angle, y, 0.0)
            {
                return Some(Cell::Face(Material::Gloomrock));
            }
        }
    }
    // the spring's grotto in the wall, its water's surface over the channel
    if let Some((across, t)) = c.stream {
        if across <= CHANNEL_HALF && t <= hall.spring && h < GROTTO_ROWS {
            return Some(Cell::Air);
        }
        if c.window && h == 0 && across > PARAPET {
            return Some(Cell::Put(HewnStone));
        }
    }
    if dome(hall, c.d, c.angle, y, 0.0) {
        // the ribs, standing out of the dome's face
        if !dome(hall, c.d, c.angle, y, -RIB_DEPTH)
            && hall.ribs.iter().any(|&a| gap(c.angle, a) * c.d < RIB_HALF)
        {
            return Some(Cell::Put(PolishedBasalt));
        }
        return Some(Cell::Air);
    }
    if dome(hall, c.d, c.angle, y, SHELL) {
        let face = dome(hall, c.d, c.angle, y, 1.0);
        if face
            && h as f32 > VAULT_FROM
            && hash(hall.key, VAULT_SALT, column.x, y, column.z)
                .is_multiple_of(VAULT_CRYSTAL_ONE_IN)
        {
            return Some(Cell::Put(CrystalTeal));
        }
        return Some(Cell::Face(Gloomrock));
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{column, tested, Shape, CAVERN_RADIUS, DIVIDE_Y, SITES, TEST_GROUND};

    /// A gravity as the engine has it: where it pulls, a unit step.
    fn pull_of(pull: Pull) -> [i32; 3] {
        match pull {
            Pull::Down => [0, -1, 0],
            Pull::Up => [0, 1, 0],
            Pull::North => [0, 0, -1],
            Pull::South => [0, 0, 1],
            Pull::East => [1, 0, 0],
            Pull::West => [-1, 0, 0],
        }
    }

    /// The body of a player: 0.6 wide, 1.8 high.
    const WIDTH: f32 = 0.6;
    const HEIGHT: f32 = 1.8;
    const NUDGE: f32 = 0.6;
    const NUDGE_STEPS: i32 = 6;

    /// The cells of a shape around la Fenêtre as the engine's gravity sees them: its crystals
    /// (all lit), its solids, its zones.
    pub(crate) struct Rim<'a> {
        shape: &'a Shape,
        w: (i32, i32),
        crystals: Vec<([i32; 3], Pull)>,
        columns: std::cell::RefCell<std::collections::HashMap<(i32, i32), Column<'a>>>,
    }

    impl<'a> Rim<'a> {
        pub(crate) fn new(shape: &'a Shape) -> Self {
            let hall = hall(shape).expect("a hall");
            let crystals = hall.bays.iter().flat_map(|b| b.crystals(hall.w)).collect();
            Self {
                shape,
                w: hall.w,
                crystals,
                columns: Default::default(),
            }
        }

        fn cell(&self, [x, y, z]: [i32; 3]) -> Cell {
            let mut columns = self.columns.borrow_mut();
            let c = columns
                .entry((x, z))
                .or_insert_with(|| column(self.shape, x, z, TEST_GROUND));
            c.cell(y)
        }

        /// Whether a body collides with the cell: what is neither air, a crystal nor a plant.
        fn solid(&self, at: [i32; 3]) -> bool {
            use Material::*;
            !matches!(
                self.cell(at),
                Cell::Air
                    | Cell::Put(
                        GravityCrystal(_) | HangingGrass | HangingFern | Liana | Water | Falls
                    )
            )
        }

        fn collides(&self, centre: [f32; 3], half: [f32; 3]) -> bool {
            let lo: Vec<i32> = (0..3)
                .map(|k| (centre[k] - half[k]).floor() as i32)
                .collect();
            let hi: Vec<i32> = (0..3)
                .map(|k| ((centre[k] + half[k]).ceil() as i32 - 1).max(lo[k]))
                .collect();
            (lo[0]..=hi[0])
                .any(|x| (lo[1]..=hi[1]).any(|y| (lo[2]..=hi[2]).any(|z| self.solid([x, y, z]))))
        }

        /// The zones the worldgen declares: la Fenêtre's column pulls down, the rest of the
        /// cavern up, from `DIVIDE_Y` to `SLAB_TOP`; the world's down elsewhere.
        fn zone(&self, [x, y, z]: [i32; 3]) -> Pull {
            let (dx, dz) = (x - self.w.0, z - self.w.1);
            let site = self.shape.site;
            let (cx, cz) = (x - site.x, z - site.z);
            if !(DIVIDE_Y..=SLAB_TOP).contains(&y) || dx * dx + dz * dz < WINDOW_RADIUS.pow(2) {
                Pull::Down
            } else if cx * cx + cz * cz < CAVERN_RADIUS.pow(2) {
                Pull::Up
            } else {
                Pull::Down
            }
        }

        /// `crystals::in_field`.
        fn in_field(cell: [i32; 3], pull: Pull, point: [f32; 3]) -> bool {
            let p = point.map(|v| v.floor() as i32);
            let step = pull_of(pull);
            let offset: Vec<i32> = (0..3).map(|k| cell[k] - p[k]).collect();
            let depth: i32 = (0..3).map(|k| offset[k] * step[k]).sum();
            let across = (0..3)
                .map(|k| (offset[k] - step[k] * depth).abs())
                .max()
                .unwrap_or(0);
            (0..4).contains(&depth) && across <= 4
        }

        /// `crystals::select_gravity`, then the zones where no field holds the point.
        pub(crate) fn select(&self, point: [f32; 3], current: Pull) -> Pull {
            let mut nearest: Option<(f32, [i32; 3], Pull)> = None;
            for &(cell, pull) in &self.crystals {
                if !Self::in_field(cell, pull, point) {
                    continue;
                }
                if pull == current {
                    return current;
                }
                let distance: f32 = (0..3)
                    .map(|k| (point[k] - (cell[k] as f32 + 0.5)).powi(2))
                    .sum();
                if nearest.is_none_or(|(d, c, _)| (distance, cell) < (d, c)) {
                    nearest = Some((distance, cell, pull));
                }
            }
            nearest.map_or_else(|| self.zone(point.map(|v| v.floor() as i32)), |n| n.2)
        }

        /// `crystals::reanchor`: where the body goes when its gravity turns, if it has room.
        pub(crate) fn reanchor(&self, at: [f32; 3], from: Pull, to: Pull) -> Option<[f32; 3]> {
            let up = |p: Pull| pull_of(p).map(|v| -v as f32);
            let base: [f32; 3] = std::array::from_fn(|k| {
                at[k] - up(from)[k] * HEIGHT / 2.0 + up(to)[k] * HEIGHT / 2.0
            });
            let axis = pull_of(to).map(|v| v.unsigned_abs() as f32);
            let half: [f32; 3] =
                std::array::from_fn(|k| if axis[k] > 0.0 { HEIGHT } else { WIDTH } / 2.0);
            let across = [[axis[2], axis[0], axis[1]], [axis[1], axis[2], axis[0]]];
            let mut nudges = vec![[0.0; 3]];
            for n in 1..=NUDGE_STEPS {
                let s = NUDGE * n as f32 / NUDGE_STEPS as f32;
                nudges.push(up(to).map(|v| v * s));
                for a in across {
                    nudges.push(a.map(|v| v * s));
                    nudges.push(a.map(|v| -v * s));
                }
            }
            nudges
                .into_iter()
                .map(|n| std::array::from_fn(|k| base[k] + n[k]))
                .find(|&place| !self.collides(place, half) && self.select(place, to) == to)
        }
    }

    #[test]
    fn a_way_of_air_leads_out_of_the_door_to_the_dry_passage() {
        // from the door's air, a 6-connected way of air leads at least 4 out past it, away
        // from W, on every site: the hall leaves the dry passage's cells to the drowned caves
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let hall = hall(&shape).expect("a hall");
            let (ux, uz) = hall.toward_door;
            let along = |x: i32, z: i32| (x - hall.w.0) as f32 * ux + (z - hall.w.1) as f32 * uz;
            let mut columns = std::collections::HashMap::new();
            let mut air = |x: i32, y: i32, z: i32| {
                let c = columns
                    .entry((x, z))
                    .or_insert_with(|| column(&shape, x, z, TEST_GROUND));
                c.cell(y) == Cell::Air
            };
            let (dx, dz) = hall.door;
            let mut seen = std::collections::HashSet::new();
            let mut todo: Vec<[i32; 3]> = (FLOOR..FLOOR + DOOR_ROWS)
                .map(|y| [dx, y, dz])
                .filter(|&[x, y, z]| air(x, y, z))
                .collect();
            assert!(!todo.is_empty(), "{site:?}: no air at the door");
            let mut out = false;
            while let Some(p) = todo.pop() {
                if !seen.insert(p) {
                    continue;
                }
                if along(p[0], p[2]) >= HALL_DOOR_DISTANCE + 4.0 {
                    out = true;
                    break;
                }
                for (a, b, c) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    let q = [p[0] + a, p[1] + b, p[2] + c];
                    let near = (q[0] - dx).abs() <= 8
                        && (q[2] - dz).abs() <= 8
                        && (FLOOR - 2..FLOOR + 8).contains(&q[1]);
                    if near
                        && along(q[0], q[2]) >= HALL_DOOR_DISTANCE - 1.0
                        && !seen.contains(&q)
                        && air(q[0], q[1], q[2])
                    {
                        todo.push(q);
                    }
                }
            }
            assert!(
                out,
                "{site:?}: no way of air out of the door at {:?}",
                hall.door
            );
        }
    }

    #[test]
    fn the_hall_has_its_floor_its_door_and_its_vault() {
        let shape = tested();
        let hall = hall(shape).expect("a hall");
        let (wx, wz) = hall.w;
        let cell = |x, y, z| column(shape, x, z, TEST_GROUND).cell(y);
        // the door's column is open from the floor up 4, over la Dalle
        let (dx, dz) = hall.door;
        for y in SLAB_TOP + 1..=SLAB_TOP + 4 {
            assert_eq!(cell(dx, y, dz), Cell::Air, "the door at {y}");
        }
        assert!(!matches!(cell(dx, SLAB_TOP, dz), Cell::Air | Cell::Keep));
        // and so is the way from the hall to it
        let (ux, uz) = hall.toward_door;
        for t in 30..=47 {
            let (x, z) = (
                wx + (t as f32 * ux).round() as i32,
                wz + (t as f32 * uz).round() as i32,
            );
            assert_eq!(cell(x, SLAB_TOP + 1, z), Cell::Air, "the way at {t}");
        }
        // the dome rises 35 to 45 over the floor
        let apex = (FLOOR..FLOOR + 60)
            .take_while(|&y| matches!(cell(wx, y, wz), Cell::Air | Cell::Put(_)))
            .last()
            .expect("air over the floor");
        assert!((FLOOR + 34..=FLOOR + 45).contains(&apex), "apex {apex}");
        // lanterns and teal crystals light it
        let mut lights = 0;
        for x in wx - 50..=wx + 50 {
            for z in wz - 50..=wz + 50 {
                let c = column(shape, x, z, TEST_GROUND);
                lights += (FLOOR..FLOOR + 50)
                    .filter(|&y| {
                        matches!(
                            c.cell(y),
                            Cell::Put(Material::Lantern | Material::CrystalTeal)
                        )
                    })
                    .count();
            }
        }
        assert!(lights > 60, "{lights} lights");
    }

    #[test]
    fn la_fenetre_is_open_through_la_dalle_and_the_zone_is_its_column() {
        // within 30 of W la Dalle is open from its top to its bottom, but for the flume and the
        // ribs; out of it, rock: no air of the hole out of the zone pulling down
        for site in [SITES[0], SITES[2]] {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let hall = hall(&shape).expect("a hall");
            let (wx, wz) = hall.w;
            let mut open = 0;
            for x in wx - 34..=wx + 34 {
                for z in wz - 34..=wz + 34 {
                    let inside = (x - wx).pow(2) + (z - wz).pow(2) < WINDOW_RADIUS.pow(2);
                    let c = column(&shape, x, z, TEST_GROUND);
                    for y in SLAB_BOTTOM..=SLAB_TOP {
                        let cell = c.cell(y);
                        if !inside {
                            assert!(
                                !matches!(cell, Cell::Air | Cell::Keep),
                                "{site:?} ({x}, {y}, {z}): {cell:?}"
                            );
                        } else if cell == Cell::Air {
                            open += 1;
                        }
                    }
                    if inside {
                        // under la Dalle, the cavern's air (or the fall and its core)
                        assert!(matches!(
                            c.cell(SLAB_BOTTOM - 1),
                            Cell::Air | Cell::Put(Material::Falls | Material::LakeLight)
                        ));
                    }
                }
            }
            assert!(open > 2500 * 15, "{open}");
        }
    }

    #[test]
    fn the_bays_turn_a_player_round_the_rim_both_ways() {
        for site in [SITES[0], SITES[1], SITES[3]] {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let rim = Rim::new(&shape);
            let hall = hall(&shape).expect("a hall");
            let w = hall.w;
            for bay in &hall.bays {
                let what = format!("{site:?}, bay {:?}", bay.out);
                // each crystal in an air cell, its holder the `pull` way solid
                for ([x, y, z], pull) in bay.crystals(w) {
                    assert_eq!(
                        rim.cell([x, y, z]),
                        Cell::Put(Material::GravityCrystal(pull)),
                        "{what}"
                    );
                    let p = pull_of(pull);
                    assert!(rim.solid([x + p[0], y + p[1], z + p[2]]), "{what}: holder");
                }
                // the flat side and the flat underside the walk needs, bare
                for s in -BAY_HALF..=BAY_HALF {
                    for along in WINDOW_RADIUS - 4..WINDOW_RADIUS {
                        let (x, z) = bay.at(w, along, s);
                        for y in SLAB_BOTTOM - 4..=SLAB_TOP + 3 {
                            assert!(!rim.solid([x, y, z]), "{what}: ({x}, {y}, {z}) in the way");
                        }
                    }
                    for along in WINDOW_RADIUS..WINDOW_RADIUS + 8 {
                        let (x, z) = bay.at(w, along, s);
                        assert!(rim.solid([x, SLAB_TOP, z]), "{what}: the floor");
                        assert!(rim.solid([x, SLAB_BOTTOM, z]), "{what}: the underside");
                        for y in SLAB_BOTTOM - 3..SLAB_BOTTOM {
                            assert!(!rim.solid([x, y, z]), "{what}: under the underside");
                        }
                        for y in SLAB_TOP + 1..=SLAB_TOP + 3 {
                            assert!(!rim.solid([x, y, z]), "{what}: over the floor");
                        }
                    }
                    let (x, z) = bay.at(w, WINDOW_RADIUS, s);
                    for y in SLAB_BOTTOM..=SLAB_TOP {
                        assert!(rim.solid([x, y, z]), "{what}: the side at {y}");
                    }
                }
                // a point `along` from W out through the bay, `s` across it, at `y`
                let point = |along: f32, y: f32, s: f32| -> [f32; 3] {
                    let o = (bay.out.0 as f32, bay.out.1 as f32);
                    let a = (bay.across.0 as f32, bay.across.1 as f32);
                    // cells' centres are at +0.5: the side's face is at along = 30 from W's
                    // cell's middle, so 30 - 0.5 + 0.5 out of its edge
                    let centre = (w.0 as f32 + 0.5, w.1 as f32 + 0.5);
                    let edge = along - 0.5;
                    [
                        centre.0 + edge * o.0 + s * a.0,
                        y,
                        centre.1 + edge * o.1 + s * a.1,
                    ]
                };
                let side = bay.pull;
                for s in [-6.0, -2.5, 0.0, 3.5, 6.0] {
                    // walking down: the floor's way, the side's and the underside's fields
                    // hold every point of the walk, each the way it pulls
                    for k in 0..40 {
                        let y = SLAB_TOP as f32 + 0.5 - k as f32 * 0.42;
                        let at = point(WINDOW_RADIUS as f32 - 0.9, y, s);
                        assert_eq!(rim.select(at, side), side, "{what}: side at {at:?}");
                    }
                    for k in 0..30 {
                        let along = WINDOW_RADIUS as f32 - 0.6 + k as f32 * 0.3;
                        let at = point(along, SLAB_BOTTOM as f32 - 0.9, s);
                        assert_eq!(rim.select(at, Pull::Up), Pull::Up, "{what}: under {at:?}");
                    }
                    // over the rim: falling off the floor's edge into the side's field
                    let off = point(WINDOW_RADIUS as f32 + 0.2, SLAB_TOP as f32 + 1.9, s);
                    assert_eq!(
                        rim.select(off, Pull::Down),
                        Pull::Down,
                        "{what}: on the floor"
                    );
                    let falling = point(WINDOW_RADIUS as f32 - 0.6, SLAB_TOP as f32 + 0.95, s);
                    assert_eq!(
                        rim.select(falling, Pull::Down),
                        side,
                        "{what}: over the rim"
                    );
                    let placed = rim.reanchor(falling, Pull::Down, side);
                    assert!(placed.is_some(), "{what}: room over the rim at {falling:?}");
                    // and back: up the side out of its field, onto the floor
                    let up = point(WINDOW_RADIUS as f32 - 0.9, SLAB_TOP as f32 + 1.02, s);
                    assert_eq!(
                        rim.select(up, side),
                        Pull::Down,
                        "{what}: up onto the floor"
                    );
                    assert!(
                        rim.reanchor(up, side, Pull::Down).is_some(),
                        "{what}: room on the floor"
                    );
                    // round the bottom edge onto la Dalle's underside
                    let under = point(WINDOW_RADIUS as f32 - 0.9, SLAB_BOTTOM as f32 - 0.02, s);
                    assert_eq!(rim.select(under, side), Pull::Up, "{what}: round the edge");
                    let placed = rim.reanchor(under, side, Pull::Up).expect("room under");
                    assert_eq!(rim.select(placed, Pull::Up), Pull::Up, "{what}");
                    // and back: off the underside's edge, up into the side's field
                    let back = point(WINDOW_RADIUS as f32 - 0.4, SLAB_BOTTOM as f32 + 0.02, s);
                    assert_eq!(
                        rim.select(back, Pull::Up),
                        side,
                        "{what}: back round the edge"
                    );
                    assert!(
                        rim.reanchor(back, Pull::Up, side).is_some(),
                        "{what}: room back on the side at {back:?}"
                    );
                    // out of the bays' fields under la Dalle, the zone keeps a body up
                    let out = point(WINDOW_RADIUS as f32 + 9.0, SLAB_BOTTOM as f32 - 0.9, s);
                    assert_eq!(rim.select(out, Pull::Up), Pull::Up, "{what}: out under");
                }
            }
        }
    }

    #[test]
    fn the_stream_falls_from_its_basin_to_the_lake_at_rest() {
        use crate::falls::tests::{falls_in, unrest, World};
        for site in [SITES[0], SITES[4]] {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let hall = hall(&shape).expect("a hall");
            let ground = |_: i32, _: i32| TEST_GROUND;
            let mut world = World::new(&shape, &ground);
            let (fx, fz) = hall.fall;
            // the fall's 5 by 5, its basin, and the channel to the spring
            let columns: Vec<(i32, i32)> = (fx - FALL_HALF..=fx + FALL_HALF)
                .flat_map(|x| (fz - FALL_HALF..=fz + FALL_HALF).map(move |z| (x, z)))
                .collect();
            let falls = falls_in(&mut world, columns.clone(), (LAKE_TOP, SLAB_TOP));
            // round its core of light, 3 by 3
            assert_eq!(
                falls.len(),
                16 * (SLAB_TOP - LAKE_TOP - 1) as usize,
                "{site:?}"
            );
            for y in LAKE_TOP + 1..SLAB_TOP {
                for (x, z) in [(fx, fz), (fx - 1, fz + 1), (fx + 1, fz - 1)] {
                    assert_eq!(world.cell((x, y, z)), Cell::Put(Material::LakeLight));
                }
            }
            for &(x, z) in &columns {
                assert_eq!(world.cell((x, SLAB_TOP, z)), Cell::Put(Material::Water));
                assert_eq!(world.cell((x, LAKE_TOP, z)), Cell::Put(Material::Water));
            }
            // nothing within 3 of it but the flume and its basin
            for x in fx - 5..=fx + 5 {
                for z in fz - 5..=fz + 5 {
                    if columns.contains(&(x, z)) {
                        continue;
                    }
                    for y in (LAKE_TOP + 1..SLAB_BOTTOM).step_by(3) {
                        assert_eq!(world.cell((x, y, z)), Cell::Air, "{site:?} ({x}, {y}, {z})");
                    }
                }
            }
            // the whole stream at rest: the fall, the basin, the channel and the spring
            let (ax, az) = hall.along;
            let mut stream = falls.clone();
            for t in 0..=hall.spring.ceil() as i32 {
                for k in -2..=2 {
                    let (x, z) = (
                        hall.w.0 + (t as f32 * ax - k as f32 * az).round() as i32,
                        hall.w.1 + (t as f32 * az + k as f32 * ax).round() as i32,
                    );
                    if world.cell((x, SLAB_TOP, z)) == Cell::Put(Material::Water) {
                        stream.push((x, SLAB_TOP, z));
                    }
                }
            }
            assert!(stream.len() > falls.len() + 40, "{site:?}: the channel");
            let unrest = unrest(&mut world, &stream);
            assert!(
                unrest.is_empty(),
                "{site:?}: {} not at rest: {:?}",
                unrest.len(),
                &unrest[..unrest.len().min(8)]
            );
        }
    }
}
