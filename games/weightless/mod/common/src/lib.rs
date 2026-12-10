//! The room of The Room Without Up and the rules of its matches, shared by its worldgen and its
//! gameplay (`docs/rfcs/space-floating.md`, section 4).
//!
//! A hollow cube, 40 blocks inside, in a void world, and one weightless zone holding it whole:
//! nothing pulls in it, the players drift, push off, fly with the jetpack and stand on any face
//! with the magnetic boots. Braise (ember orange) starts on the west wall, Givre (frost cyan) on
//! the east one; the four other walls are grey. Each wall is panelled, seamed in a darker grey,
//! lit by glowcrystals at the crossings of its seams, and framed in basalt along the edges of
//! the cube. Copper crates, basalt plates and bars float inside as cover, and a core of
//! glowcrystal hangs at the centre. Under the room, out of the zone, the glass gallery where the
//! players wait and the spectators watch, looking up through a window in the bottom wall.
//!
//! The room is symmetric across the plane `x = 0`: the cell `x` mirrors `-1 - x`, and Braise's
//! half mirrors Givre's.
//!
//! A plain library with no import of the game, tested natively.

/// The inner cells of the room: `-HALF..HALF` on x and on z, `INNER_LOW..=INNER_HIGH` on y; the
/// walls are the cells just past them.
pub const HALF: i32 = 20;
/// The bottom wall's height, and the top wall's.
pub const BOTTOM_Y: i32 = 80;
pub const TOP_Y: i32 = BOTTOM_Y + 2 * HALF + 1;
pub const INNER_LOW: i32 = BOTTOM_Y + 1;
pub const INNER_HIGH: i32 = TOP_Y - 1;
/// The middle of the room, a point.
pub const CENTRE: [f32; 3] = [0.0, (INNER_LOW + HALF) as f32, 0.0];

/// The seams of a wall, in its coordinates (`-HALF..HALF`, mirrored as the room): four panels of
/// 9 each way, a seam between them, the middle one 2 wide.
const SEAMS: [i32; 4] = [-11, -1, 0, 10];
/// The glowcrystals of a wall: at the crossings of its outer seams, and the 2 by 2 crossing of
/// its middle ones.
const LAMP_SEAMS: [i32; 2] = [-11, 10];
const MIDDLE_SEAMS: [i32; 2] = [-1, 0];
/// The window of the bottom wall, over the gallery: its cells `-WINDOW..WINDOW` each way.
pub const WINDOW: i32 = 4;

/// The glass gallery under the room, out of the zone: its floor's height, its half size (its
/// cells `-GALLERY_HALF..GALLERY_HALF` each way, mirrored as the room), and its roof's height.
pub const GALLERY_Y: i32 = 64;
pub const GALLERY_HALF: i32 = 6;
pub const GALLERY_ROOF: i32 = GALLERY_Y + 5;
/// Where the players wait for the match and the spectators watch: their feet, in the gallery.
pub const WAITING_SPAWN: [f32; 3] = [0.0, (GALLERY_Y + 1) as f32, 0.0];

/// The weightless zone (the mod API's `zone`): a vertical cylinder round the column
/// `ZONE_CENTRE`, of radius `ZONE_RADIUS`, from `ZONE_BOTTOM` to `ZONE_TOP`. It holds the whole
/// room with a margin of `ZONE_MARGIN` blocks over its corners, its top and its bottom, so that
/// its look has eased in everywhere a player can be (`zone_look::EASE_BLOCKS`), and leaves the
/// gallery out.
pub const ZONE_CENTRE: (i32, i32) = (0, 0);
pub const ZONE_MARGIN: i32 = 8;
pub const ZONE_RADIUS: u32 = 38;
pub const ZONE_BOTTOM: i32 = BOTTOM_Y - ZONE_MARGIN;
pub const ZONE_TOP: i32 = TOP_Y + ZONE_MARGIN;
/// The zone's look (`ZoneLook`): the colour of the light of what nothing lights, a cool white,
/// its brightness as a share of a cave's, and the colour of its haze.
pub const LOOK_LIGHT: u32 = 0xD8E4FF;
pub const LOOK_BRIGHTNESS: f32 = 10.0;
pub const LOOK_HAZE: u32 = 0x1A2233;

/// The box of a player standing (`shared::players::PLAYER_WIDTH`, `PLAYER_HEIGHT`).
pub const PLAYER_WIDTH: f32 = 0.8;
pub const PLAYER_HEIGHT: f32 = 1.8;
/// How far from its wall a player is put at the start: within the reach of the magnetic boots
/// (`MAGNET_REACH`, 0.05 block), which catch it there.
pub const WALL_GAP: f32 = 0.01;
/// The places of a side's players on its wall, as (up, across) from the wall's middle, in
/// blocks: the first ones farthest apart.
pub const SPOTS: [(f32, f32); 8] = [
    (3.0, -3.0),
    (-3.0, 3.0),
    (3.0, 3.0),
    (-3.0, -3.0),
    (6.5, 0.0),
    (-6.5, 0.0),
    (0.0, 6.5),
    (0.0, -6.5),
];

/// The hits a side needs to win, the time of a match (then the side ahead wins, a tie is a
/// draw), and the seconds from which the clock shows red.
pub const HITS_TO_WIN: u32 = 10;
pub const TIME_SECS: u64 = 300;
pub const URGENT_SECS: u64 = 30;
/// How long a player hit stays frozen: it drifts, without its jetpack, its boots or its weapons.
pub const FREEZE_SECS: u64 = 3;
/// How fast a hit throws its target away from the one who struck, in blocks per second.
pub const HIT_PUSH: f32 = 4.0;
/// A fall of health of at least this, in a tick, is a hit.
pub const HIT_DAMAGE: u32 = 1;

pub const TICKS_PER_SECOND: u64 = 20;

/// What each player holds, slot by slot: a bow, a dagger, and arrows; and the accessories lent,
/// locked: the jetpack and the magnetic boots.
pub const ITEMS: [(u8, &str, u32); 3] = [(0, "bow", 1), (1, "dagger", 1), (8, "arrow", 64)];
pub const ARROW_ITEM: &str = "arrow";
pub const ARROW_SLOT: u8 = 8;
/// Below so many arrows, a player not frozen is given its arrows again.
pub const ARROWS_LOW: u32 = 16;
pub const LOADOUT: [&str; 2] = ["jetpack", "magnetic_boots"];

/// The blocks of the room, by their names in the content.
pub const PANEL_BLOCK: &str = "light_gray_concrete";
pub const SEAM_BLOCK: &str = "gray_concrete";
pub const FRAME_BLOCK: &str = "polished_basalt";
pub const LAMP_BLOCK: &str = "glowcrystal";
pub const GLASS_BLOCK: &str = "glass";
pub const CRATE_BLOCK: &str = "copper_block";
pub const PLATE_BLOCK: &str = "polished_basalt";
pub const CORE_BLOCK: &str = "glowcrystal";
pub const FLOOR_BLOCK: &str = "polished_basalt";
pub const SIDE_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];

/// The colour tags of the sides in the side panel, and their names.
pub const SIDE_TAGS: [&str; 2] = ["{ember}", "{frost}"];
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// What the room and its gallery hold in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// A panel of a grey wall, or of the wall of a side.
    Panel,
    Side(usize),
    /// The seams between the panels, and the frame along the cube's edges.
    Seam,
    Frame,
    /// A glowcrystal of a wall or of the gallery's floor.
    Lamp,
    /// The glass of the window and of the gallery.
    Glass,
    /// The cover floating inside: crates, plates and bars, and the core.
    Crate,
    Plate,
    Core,
    /// The gallery's floor.
    Floor,
}

impl Cell {
    /// The name of its block in the content; none for air.
    pub fn block(self) -> Option<&'static str> {
        Some(match self {
            Cell::Air => return None,
            Cell::Panel => PANEL_BLOCK,
            Cell::Side(side) => SIDE_BLOCKS[side % 2],
            Cell::Seam => SEAM_BLOCK,
            Cell::Frame => FRAME_BLOCK,
            Cell::Lamp => LAMP_BLOCK,
            Cell::Glass => GLASS_BLOCK,
            Cell::Crate => CRATE_BLOCK,
            Cell::Plate => PLATE_BLOCK,
            Cell::Core => CORE_BLOCK,
            Cell::Floor => FLOOR_BLOCK,
        })
    }
}

/// A box of cells, both corners included.
type Box3 = ([i32; 3], [i32; 3]);

/// The cover of Braise's half (x below 0), mirrored into Givre's, and the pieces across the
/// middle (given by their Braise half too, `x` of -1 or less): each a box and what fills it.
const COVER: [(Box3, Cell); 11] = [
    // the plates before the wall of the side, out of the straight line of every place: one
    // amid the first four, one beside the fifth
    (([-12, 99, -1], [-12, 102, 1]), Cell::Plate),
    (([-9, 106, 4], [-9, 109, 8]), Cell::Plate),
    // the crates
    (([-10, 85, -15], [-8, 87, -13]), Cell::Crate),
    (([-10, 114, 12], [-8, 116, 14]), Cell::Crate),
    (([-17, 86, 12], [-15, 88, 14]), Cell::Crate),
    (([-17, 113, -16], [-15, 115, -14]), Cell::Crate),
    (([-6, 95, 10], [-4, 97, 12]), Cell::Crate),
    (([-6, 105, -13], [-4, 107, -11]), Cell::Crate),
    // the core, and the two bars across the middle, over and under it
    (([-2, 99, -2], [-1, 102, 1]), Cell::Core),
    (([-1, 90, -9], [-1, 90, 8]), Cell::Plate),
    (([-1, 112, -9], [-1, 112, 8]), Cell::Plate),
];

/// The x of Braise's half `x` stands for: itself there, its mirror in Givre's.
fn fold(x: i32) -> i32 {
    if x < 0 {
        x
    } else {
        -1 - x
    }
}

/// What floats in the room at the inner cell `(x, y, z)`.
fn cover(x: i32, y: i32, z: i32) -> Cell {
    let u = fold(x);
    COVER
        .iter()
        .find(|(([x0, y0, z0], [x1, y1, z1]), _)| {
            (*x0..=*x1).contains(&u) && (*y0..=*y1).contains(&y) && (*z0..=*z1).contains(&z)
        })
        .map_or(Cell::Air, |&(_, fill)| fill)
}

/// What a wall holds at `(a, b)` in its coordinates (`-HALF..HALF` each way), its panels being
/// `panel`.
fn wall(a: i32, b: i32, panel: Cell) -> Cell {
    let lamp = (LAMP_SEAMS.contains(&a) && LAMP_SEAMS.contains(&b))
        || (MIDDLE_SEAMS.contains(&a) && MIDDLE_SEAMS.contains(&b));
    if lamp {
        Cell::Lamp
    } else if SEAMS.contains(&a) || SEAMS.contains(&b) {
        Cell::Seam
    } else {
        panel
    }
}

/// Whether the cell `(x, y, z)` is inside the room, out of its walls.
pub fn inside(x: i32, y: i32, z: i32) -> bool {
    (-HALF..HALF).contains(&x)
        && (-HALF..HALF).contains(&z)
        && (INNER_LOW..=INNER_HIGH).contains(&y)
}

/// What the room holds at `(x, y, z)`, its walls included.
fn room(x: i32, y: i32, z: i32) -> Cell {
    let on_x = x == -HALF - 1 || x == HALF;
    let on_z = z == -HALF - 1 || z == HALF;
    let on_y = y == BOTTOM_Y || y == TOP_Y;
    let within = |v: i32| (-HALF - 1..=HALF).contains(&v);
    if !within(x) || !within(z) || !(BOTTOM_Y..=TOP_Y).contains(&y) {
        return Cell::Air;
    }
    // the wall coordinates of a height
    let h = y - (INNER_LOW + HALF);
    match (on_x, on_y, on_z) {
        (false, false, false) => cover(x, y, z),
        (true, false, false) => wall(h, z, Cell::Side(usize::from(x == HALF))),
        (false, false, true) => wall(x, h, Cell::Panel),
        (false, true, false)
            if y == BOTTOM_Y
                && (-WINDOW..WINDOW).contains(&x)
                && (-WINDOW..WINDOW).contains(&z) =>
        {
            Cell::Glass
        }
        (false, true, false) => wall(x, z, Cell::Panel),
        _ => Cell::Frame,
    }
}

/// What the gallery holds at `(x, y, z)`.
fn gallery(x: i32, y: i32, z: i32) -> Cell {
    // how far from the middle, 0 for its two middle cells
    let (ax, az) = (-1 - fold(x), -1 - fold(z));
    if ax >= GALLERY_HALF || az >= GALLERY_HALF || !(GALLERY_Y..=GALLERY_ROOF).contains(&y) {
        return Cell::Air;
    }
    let edge = ax == GALLERY_HALF - 1 || az == GALLERY_HALF - 1;
    match y {
        GALLERY_Y if ax == GALLERY_HALF - 3 && az == GALLERY_HALF - 3 => Cell::Lamp,
        GALLERY_Y => Cell::Floor,
        GALLERY_ROOF => Cell::Glass,
        _ if edge => Cell::Glass,
        _ => Cell::Air,
    }
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    match gallery(x, y, z) {
        Cell::Air => room(x, y, z),
        other => other,
    }
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    ([-HALF - 1, GALLERY_Y, -HALF - 1], [HALF, TOP_Y, HALF])
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    let ([_, y0, _], [_, y1, _]) = region();
    (y0..=y1).rev().find(|&y| cell(x, y, z) != Cell::Air)
}

/// Whether the weightless zone holds the cell `(x, y, z)`, as the engine reads a zone
/// (`shared::world::Zone::holds_cell`: the centre of the cell within the radius of the centre
/// of the zone's column, its height within its bottom and its top).
pub fn zone_holds(x: i32, y: i32, z: i32) -> bool {
    let (dx, dz) = (i64::from(x - ZONE_CENTRE.0), i64::from(z - ZONE_CENTRE.1));
    let r = i64::from(ZONE_RADIUS);
    (ZONE_BOTTOM..=ZONE_TOP).contains(&y) && dx * dx + dz * dz < r * r
}

/// The x of the inner face of the wall of `side`: Braise's west, Givre's east.
pub fn wall_face(side: usize) -> f32 {
    if side.is_multiple_of(2) {
        -HALF as f32
    } else {
        HALF as f32
    }
}

/// Where the player `index` of `side` starts a match: its feet, standing as in the world, its
/// box against its side's wall (`WALL_GAP`), where its magnetic boots catch it; and the yaw that
/// looks across the room (in degrees, 0 toward -z, 90 toward -x, 270 toward +x).
pub fn spawn(side: usize, index: usize) -> ([f32; 3], f32) {
    let (up, across) = SPOTS[index % SPOTS.len()];
    let off = PLAYER_WIDTH / 2.0 + WALL_GAP;
    let (x, yaw) = if side.is_multiple_of(2) {
        (wall_face(0) + off, 270.0)
    } else {
        (wall_face(1) - off, 90.0)
    };
    let centre_y = CENTRE[1] + up;
    ([x, centre_y - PLAYER_HEIGHT / 2.0, across], yaw)
}

/// The ticks of the match left, `elapsed` ticks in.
pub fn left_ticks(elapsed: u64) -> u64 {
    (TIME_SECS * TICKS_PER_SECOND).saturating_sub(elapsed)
}

/// Whether a match is over at `hits` (those each side scored), `elapsed` ticks in: a side
/// reached `needed`, or the time is up.
pub fn decided(hits: [u32; 2], needed: u32, elapsed: u64) -> bool {
    hits.iter().any(|&h| h >= needed) || left_ticks(elapsed) == 0
}

/// The places of the two sides by their keys (the hits), 1 for the more, a tie sharing it.
pub fn placements(keys: [u32; 2]) -> [u32; 2] {
    [
        1 + u32::from(keys[1] > keys[0]),
        1 + u32::from(keys[0] > keys[1]),
    ]
}

/// Whether the side of place `placement` among `placements` won the match: first, and alone.
pub fn won(placement: u32, placements: [u32; 2]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// The side whose players a hit on a player of `struck` counts for: the other one.
pub fn scoring_side(struck: usize) -> usize {
    1 - struck % 2
}

/// The bots' bows (`gameplay`): each bot draws for `DRAW_TICKS` of every `SHOT_TICKS`, then lets
/// go, aiming where its foe was as it began to draw, as a person reacts: a foe that moved since
/// is missed.
pub const SHOT_TICKS: u64 = 120;
pub const DRAW_TICKS: u64 = 26;
/// By how much each shot of a bot misses the place it aims at, shot after shot, as an angle in
/// radians: arrows fly straight here, so an error of a block at the target is a miss, and the
/// farther the foe, the wider. Most shots go wide of a foe across the room; the few near ones hit
/// a foe that holds still, nearer ones more often.
pub const AIM_ERRORS: [f32; 8] = [0.05, 0.012, 0.08, 0.035, 0.11, 0.06, 0.025, 0.09];

/// Where a bot whose eyes are at `from` aims its shot number `shot` at a foe it saw at `at`: off
/// the line to it by the angle `AIM_ERRORS[shot]`, each shot to another side of it.
pub fn bot_aim(from: [f32; 3], at: [f32; 3], shot: u64) -> [f32; 3] {
    let d = [at[0] - from[0], at[1] - from[1], at[2] - from[2]];
    let range = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if range < 1e-3 {
        return at;
    }
    let d = d.map(|v| v / range);
    // two ways across the line, and the side of it this shot goes to: turned by the golden
    // angle from a shot to the next
    let helper = if d[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(d, helper));
    let w = cross(d, u);
    let turn = shot as f32 * 2.399_963;
    let error = AIM_ERRORS[(shot % AIM_ERRORS.len() as u64) as usize];
    let off = range * error.tan();
    std::array::from_fn(|k| at[k] + (u[k] * turn.cos() + w[k] * turn.sin()) * off)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / length)
}

/// The velocity a hit throws its target with: away from `from` (the one who struck, when it is
/// known), else nowhere.
pub fn push(at: [f32; 3], from: Option<[f32; 3]>) -> [f32; 3] {
    let Some(from) = from else {
        return [0.0; 3];
    };
    let d = [at[0] - from[0], at[1] - from[1], at[2] - from[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length < 1e-3 {
        return [0.0; 3];
    }
    d.map(|v| v / length * HIT_PUSH)
}

/// A line of the side panel that each client shows in its language: the text of `key`, its
/// `{0}`, `{1}`... replaced by `args`, each translated when it is a key too (the kit's
/// `sidebar::lang`, which this crate, without the kit, writes the same way).
pub fn lang(key: &str, args: &[&str]) -> String {
    let mut line = format!("\u{1F}{key}");
    for arg in args {
        line.push('\u{1F}');
        line.push_str(arg);
    }
    line
}

/// `ticks` as `m:ss`.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub side: usize,
    /// The hits it landed, and the times it was frozen.
    pub hits: u32,
    pub frozen: u32,
}

/// The side panel: the hits needed, the score, the time left, then the players and the viewer's
/// side (`None` for a spectator). The kit cuts a line at 40 characters, its colour tags not
/// counted: each line fits.
pub fn sidebar(
    hits: [u32; 2],
    needed: u32,
    elapsed: u64,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![
        lang("weightless.sidebar.first_to", &[&needed.to_string()]),
        format!(
            "{{ember}}{} {}{{/}} - {{frost}}{} {}",
            SIDE_NAMES[0], hits[0], hits[1], SIDE_NAMES[1],
        ),
        lang(
            "weightless.sidebar.time_left",
            &[&clock(left_ticks(elapsed))],
        ),
        String::new(),
        lang("weightless.sidebar.header", &[]),
    ];
    let mut order: Vec<&Row> = rows.iter().collect();
    order.sort_by_key(|row| row.side);
    for row in order.into_iter().take(8) {
        let name: String = row.name.chars().take(14).collect();
        let tag = SIDE_TAGS[row.side % 2];
        lines.push(format!(
            "{tag}{name:<15}{{/}}{:>6}{:>8}",
            row.hits, row.frozen
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let side = rows[index].side % 2;
            lang(
                "weightless.sidebar.you",
                &[SIDE_TAGS[side], SIDE_NAMES[side]],
            )
        }
        None => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests;
