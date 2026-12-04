//! The map of Le Brasier, the hub of the official network, shared by the lobby's two mods: a green
//! island floating in the morning light over a sea of clouds, the Heart, and around it a ring of
//! nine smaller islands (`ISLETS`), one per mode, each a district of its mode. At the centre of
//! the Heart grows the Heartcrystal, taller with the rounds of the week (`crystal_stage`); the
//! spawn faces it from the south. Its meadows hold the host of Game Night, the board of the daily
//! challenges with its Herald, the Hall of Records, the Workshop, the Fisher's Pontoon and the
//! Trial Forge, two waterfalls pouring off its edge, three great trees, and along its west cliffs
//! La Voie du Vertige, a secret parkour with twelve embers to find (`embers`).
//!
//! Each islet holds the majestic frame of its mode's portal, its host, and what tells its mode
//! from afar (`Signature`): a half-built giant for Replica, crumbling floors for Collapse, a
//! parkour in the air for The Maze, a wall with shaped holes, a pitch and its ball, a cage, a
//! trapped corridor, a shaft into the island, islets with beds. Jump pads (`pads`) link the Heart
//! and each islet, and each islet and its two neighbours, both ways; their flights are clear of
//! every block. `worldgen` lays the map into the chunks (`Column`), `gameplay` tests the players
//! against its zones and tells the clients where its floating titles and portal films go: both
//! read the same constants, so the zones are where the frames stand.
//!
//! The Heart's top is at `SURFACE_Y`, the height of the block a new player of a void world
//! stands on (`server::world::generation::VOID_SPAWN_HEIGHT`). Pure, with no dependency: tested
//! natively.

use std::sync::OnceLock;

/// The height of the top of the Heart; the islets stand `Islet::rise` higher.
pub const SURFACE_Y: i32 = 64;
/// Where the players appear and respawn: their feet, on the gold block south of the crystal.
pub const SPAWN: [f32; 3] = [0.5, (SURFACE_Y + 1) as f32, 12.5];
/// The way the players face at the spawn, in degrees as `players.teleport-facing` takes it:
/// north, to the crystal and the island of Replica beyond.
pub const SPAWN_YAW: f32 = 0.0;
/// The top and the underside of the sea of clouds under the islands (the worldgen's veil).
pub const VEIL_TOP: i32 = 38;
pub const VEIL_BOTTOM: i32 = 26;
/// Feet under this height fell into the clouds: they go back to `SPAWN`.
pub const FALL_Y: f32 = 34.0;
/// The time of day of the hub, in ticks from sunset (`world.set-time-of-day`): a golden late
/// morning, the sun some 55 degrees over the horizon.
pub const MORNING: u32 = 15700;

/// The radius of the Heart, before the waves of its edge.
const HEART: f32 = 34.0;
/// The radius of the basin of the crystal, of its rim, and of the dais around it.
const BASIN: f32 = 3.5;
const BASIN_RIM: f32 = 4.6;
const DAIS: f32 = 6.5;
/// The radius of the plaza around the crystal, and of its ring.
const PLAZA: f32 = 12.5;
const PLAZA_RING: f32 = 13.5;
/// The distance of the islets from the centre, and their radius before their waves.
pub const RING: f32 = 88.0;
const ISLET: f32 = 15.5;
/// How far along its way from the islet's centre the frame of its portal stands: on the side of
/// the Heart.
const FRAME_ALONG: i32 = -2;
/// The half width and the height of the opening of a frame.
const OPENING_HALF: i32 = 2;
const OPENING_HEIGHT: i32 = 7;
/// How far from the centre of their island the pads stand, and the landings of the flights to
/// it, toward the island they link.
const HEART_PAD: f32 = 27.0;
const HEART_LANDING: f32 = 20.0;
const ISLET_PAD: f32 = 12.0;
const ISLET_LANDING: f32 = 6.0;
const NEIGHBOUR_LANDING: f32 = 8.5;
/// The box of the whole map, from the centre on x and z, and its top.
const REACH: i32 = 108;
const TOP: i32 = SURFACE_Y + 32;

/// The sixteen dyes, in the order the content names their blocks (`<colour>_wool`,
/// `<colour>_lantern`, `<colour>_stained_glass`, `<colour>_concrete`...): a colour of the map is
/// an index of it.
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
const LIGHT_BLUE: u8 = 3;
const YELLOW: u8 = 4;
const LIME: u8 = 5;
const PINK: u8 = 6;
const CYAN: u8 = 9;
const PURPLE: u8 = 10;
const BLUE: u8 = 11;
const BROWN: u8 = 12;
const RED: u8 = 14;
const BLACK: u8 = 15;

/// The look of the film of light in a portal, as the `scenery` interface names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Film {
    Ember,
    Frost,
    Aurora,
    Verdant,
    Prism,
    Abyss,
    Storm,
    Gold,
}

/// An islet of the ring: a district of its mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Islet {
    /// The game's id in the hub's catalogue (`network.toml`), which `/play` takes too.
    pub game: &'static str,
    /// Its English name, as the catalogue's.
    pub name: &'static str,
    /// The colour of its frame, its lanterns and its pads, an index of `COLOURS`.
    pub colour: u8,
    /// The colour of its floating title and of the film of its portal, as `0xRRGGBB`.
    pub rgb: u32,
    pub film: Film,
    /// The kind of mob of its host, who shows the card of the mode.
    pub host: &'static str,
    /// How much higher than the Heart its top is.
    pub rise: i32,
}

const fn islet(
    game: &'static str,
    name: &'static str,
    colour: u8,
    rgb: u32,
    film: Film,
    host: &'static str,
    rise: i32,
) -> Islet {
    Islet {
        game,
        name,
        colour,
        rgb,
        film,
        host,
        rise,
    }
}

/// The islets, by their slot on the ring: the first north, behind the crystal as the spawn sees
/// it, then every 40 degrees towards the west, the south and the east.
pub const ISLETS: [Islet; 9] = [
    islet(
        "replica",
        "Replica",
        YELLOW,
        0xFFD84A,
        Film::Gold,
        "mason",
        4,
    ),
    islet(
        "floor",
        "Collapse",
        LIGHT_BLUE,
        0x6FD3FF,
        Film::Frost,
        "farmer",
        1,
    ),
    islet(
        "course",
        "The Maze",
        LIME,
        0x9BE23A,
        Film::Verdant,
        "cartographer",
        6,
    ),
    islet(
        "wall",
        "The Wall",
        ORANGE,
        0xFF8A2A,
        Film::Ember,
        "shepherd",
        2,
    ),
    islet("pass", "The Pass", PINK, 0xFF8FC0, Film::Prism, "mason", 0),
    islet("arena", "The Cage", RED, 0xFF4A3D, Film::Storm, "healer", 3),
    islet(
        "trapline",
        "Trapline",
        CYAN,
        0x3FE0D0,
        Film::Aurora,
        "librarian",
        1,
    ),
    islet(
        "descent",
        "The Descent",
        PURPLE,
        0xB678FF,
        Film::Abyss,
        "cartographer",
        5,
    ),
    islet(
        "bedwars",
        "Bed Wars",
        BLUE,
        0x5A8CFF,
        Film::Aurora,
        "smith",
        3,
    ),
];

/// The islet of `game`, if the hub has one.
pub fn portal(game: &str) -> Option<&'static Islet> {
    ISLETS.iter().find(|islet| islet.game == game)
}

/// The angle of the slot `slot` of the ring, in radians, from +x towards +z.
fn slot_angle(slot: usize) -> f32 {
    (270.0 - 40.0 * slot as f32).to_radians()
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

    /// The height of its top.
    pub fn top(&self) -> i32 {
        SURFACE_Y + self.rise
    }

    /// The cell at the centre of the islet.
    pub fn centre(&self) -> (i32, i32) {
        let angle = self.angle();
        (
            (RING * angle.cos()).round() as i32,
            (RING * angle.sin()).round() as i32,
        )
    }

    /// The unit step on x or z of its way: from the Heart's side through the frame, outward.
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

    /// The point `along` and `across` from its centre, in blocks, `h` over its top.
    fn point(&self, along: f32, across: f32, h: f32) -> [f32; 3] {
        let ((cx, cz), (dx, dz)) = (self.centre(), self.dir());
        let (dx, dz) = (dx as f32, dz as f32);
        [
            cx as f32 + 0.5 + dx * along - dz * across,
            (self.top() + 1) as f32 + h,
            cz as f32 + 0.5 + dz * along + dx * across,
        ]
    }

    /// The cell at the centre of the frame's sill, the middle of its opening's bottom row.
    pub fn sill(&self) -> [i32; 3] {
        let (x, z) = self.world(FRAME_ALONG, 0);
        [x, self.top(), z]
    }

    /// The box of the opening of its frame, which the film of its portal fills: thin along its
    /// way, at the middle of the frame.
    pub fn film_box(&self) -> ([f32; 3], [f32; 3]) {
        let along = FRAME_ALONG as f32;
        let half = OPENING_HALF as f32 + 0.5;
        let a = self.point(along - 0.1, -half, 0.0);
        let b = self.point(along + 0.1, half, OPENING_HEIGHT as f32);
        (
            [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        )
    }

    /// Where its floating title goes: high over its signature, seen from the spawn.
    pub fn title_at(&self) -> [f32; 3] {
        self.point(6.0, 0.0, 24.0)
    }

    /// Whether the cell `(x, y, z)` is in the zone of this islet's portal: the opening of its
    /// frame and the cells just past it, from the floor up.
    pub fn zone_holds(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (FRAME_ALONG..=FRAME_ALONG + 1).contains(&along)
            && across.abs() <= OPENING_HALF
            && (self.top() + 1..=self.top() + OPENING_HEIGHT).contains(&y)
    }

    /// Whether the cell `(x, y, z)` is near enough the frame for the name of its mode to be
    /// shown.
    pub fn near(&self, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (FRAME_ALONG - 8..=FRAME_ALONG + 2).contains(&along)
            && across.abs() <= 6
            && (self.top() - 2..=self.top() + 10).contains(&y)
    }

    /// The cell of its host's stand, on its top, `(along, across)`: the first of a few spots
    /// beside the plaza that is clear of its pads and its landings.
    fn host_cell(&self) -> (i32, i32) {
        const SPOTS: [(i32, i32); 6] = [(-5, 7), (-5, -7), (-8, 7), (-8, -7), (-10, 5), (-10, -5)];
        let slot = self.slot();
        let clear = |&&(along, across): &&(i32, i32)| {
            pads().iter().all(|pad| {
                let cells = [
                    (pad.on == Isle::Islet(slot)).then_some((pad.at, 4)),
                    (pad.to == Isle::Islet(slot)).then_some((pad.landing, 3)),
                ];
                cells.into_iter().flatten().all(|(cell, apart)| {
                    let (a, c) = self.local(cell[0], cell[2]);
                    (a - along).abs().max((c - across).abs()) >= apart
                })
            })
        };
        *SPOTS.iter().find(clear).unwrap_or(&SPOTS[0])
    }

    /// Where the feet of its host stand: on the gold of its stand, beside the frame.
    pub fn host_feet(&self) -> [f32; 3] {
        let (along, across) = self.host_cell();
        let (x, z) = self.world(along, across);
        [x as f32 + 0.5, (self.top() + 1) as f32, z as f32 + 0.5]
    }
}

/// An island of the map: the Heart, or an islet of the ring by its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isle {
    Heart,
    Islet(usize),
}

impl Isle {
    /// The point at the centre of its top, in blocks, and the height of its top.
    fn centre(self) -> ([f32; 2], i32) {
        match self {
            Isle::Heart => ([0.5, 0.5], SURFACE_Y),
            Isle::Islet(slot) => {
                let (x, z) = ISLETS[slot].centre();
                ([x as f32 + 0.5, z as f32 + 0.5], ISLETS[slot].top())
            }
        }
    }

    /// The islet, if it is one.
    pub fn islet(self) -> Option<&'static Islet> {
        match self {
            Isle::Heart => None,
            Isle::Islet(slot) => Some(&ISLETS[slot]),
        }
    }

    /// The colour of its pads' wool, an index of `COLOURS`, and of the labels to it.
    fn colour(self) -> u8 {
        self.islet().map_or(WHITE, |islet| islet.colour)
    }

    /// The colour of the labels of the pads to it, as `0xRRGGBB`.
    pub fn rgb(self) -> u32 {
        self.islet().map_or(0xFFF4C2, |islet| islet.rgb)
    }

    /// The key of its name in `data/lang/*.ron`.
    pub fn name_key(self) -> String {
        match self.islet() {
            Some(islet) => format!("{}.name", islet.game),
            None => "lobby.heart.name".to_string(),
        }
    }
}

/// A jump pad: a gold block in a ring of the colour of where it sends, on the island `on`, that
/// throws whoever steps on it to the landing on the island `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
    pub on: Isle,
    pub to: Isle,
    /// The gold block at its centre.
    pub at: [i32; 3],
    /// The block the flight lands on, on `to`.
    pub landing: [i32; 3],
}

/// The cell `distance` from the centre of `on` toward the centre of `to`, on the top of `on`.
fn toward(on: Isle, to: Isle, distance: f32) -> [i32; 3] {
    let (([ax, az], top), ([bx, bz], _)) = (on.centre(), to.centre());
    let (dx, dz) = (bx - ax, bz - az);
    let length = (dx * dx + dz * dz).sqrt();
    [
        (ax + dx / length * distance).floor() as i32,
        top,
        (az + dz / length * distance).floor() as i32,
    ]
}

/// The pad of `on` to `to`.
fn pad(on: Isle, to: Isle) -> Pad {
    let (pad, landing) = match (on, to) {
        (Isle::Heart, _) => (HEART_PAD, ISLET_LANDING),
        (_, Isle::Heart) => (ISLET_PAD, HEART_LANDING),
        _ => (ISLET_PAD, NEIGHBOUR_LANDING),
    };
    Pad {
        on,
        to,
        at: toward(on, to, pad),
        landing: toward(to, on, landing),
    }
}

/// Every jump pad: one on the Heart to each islet and one back on each islet, and one on each
/// islet to each of its two neighbours.
pub fn pads() -> &'static [Pad] {
    static PADS: OnceLock<Vec<Pad>> = OnceLock::new();
    PADS.get_or_init(|| {
        let mut pads = Vec::new();
        for slot in 0..ISLETS.len() {
            let here = Isle::Islet(slot);
            let next = Isle::Islet((slot + 1) % ISLETS.len());
            let previous = Isle::Islet((slot + ISLETS.len() - 1) % ISLETS.len());
            pads.push(pad(Isle::Heart, here));
            pads.push(pad(here, Isle::Heart));
            pads.push(pad(here, next));
            pads.push(pad(here, previous));
        }
        pads
    })
}

/// The pad whose 3 by 3 the cell `(x, z)` is in, on the top `y` of its island.
fn pad_of(x: i32, y: i32, z: i32) -> Option<&'static Pad> {
    pads()
        .iter()
        .find(|pad| pad.at[1] == y && (x - pad.at[0]).abs() <= 1 && (z - pad.at[2]).abs() <= 1)
}

impl Pad {
    /// The feet of a player standing at the centre of the pad, and at the landing.
    fn feet(cell: [i32; 3]) -> [f32; 3] {
        [
            cell[0] as f32 + 0.5,
            (cell[1] + 1) as f32,
            cell[2] as f32 + 0.5,
        ]
    }

    /// The velocity of its launch, in blocks per second.
    pub fn launch(&self) -> [f32; 3] {
        launch_velocity(Pad::feet(self.at), Pad::feet(self.landing))
    }

    /// Where the label over it goes, saying where it sends.
    pub fn label_at(&self) -> [f32; 3] {
        let [x, y, z] = Pad::feet(self.at);
        [x, y + 2.4, z]
    }

    /// The box of the thin film of light over it, which shows it from afar.
    pub fn film_box(&self) -> ([f32; 3], [f32; 3]) {
        let [x, y, z] = Pad::feet(self.at);
        ([x - 1.5, y + 0.02, z - 1.5], [x + 1.5, y + 0.12, z + 1.5])
    }

    /// The flight of its launch: its feet `t` seconds after it, until it lands.
    fn flight(&self) -> Flight {
        let (from, to) = (Pad::feet(self.at), Pad::feet(self.landing));
        Flight {
            from,
            velocity: self.launch(),
            duration: rise_and_time(from, to).1,
        }
    }
}

/// The pad feet at `feet` stand on, if any.
pub fn pad_at(feet: [f32; 3]) -> Option<&'static Pad> {
    let (x, y, z) = cell_of(feet);
    if feet[1] - y as f32 > 0.25 {
        return None;
    }
    pad_of(x, y - 1, z)
}

/// How strongly gravity pulls a player down (`shared::players::GRAVITY`).
const GRAVITY: f32 = 30.0;

/// How high a launch from `from` to `to` rises over the higher of its ends, in blocks: higher for
/// the longer flights.
fn apex(from: [f32; 3], to: [f32; 3]) -> f32 {
    let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
    6.0 + (dx * dx + dz * dz).sqrt() * 0.08
}

/// The velocity, in blocks per second, that carries feet at `from` to `to` through the air
/// under the engine's gravity, with no drag: the launch of a jump pad (`players.launch`). The
/// flight rises `apex` over the higher end.
pub fn launch_velocity(from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    let (up, flight) = rise_and_time(from, to);
    [(to[0] - from[0]) / flight, up, (to[2] - from[2]) / flight]
}

/// The upward speed of the launch from `from` to `to`, and the seconds it flies.
fn rise_and_time(from: [f32; 3], to: [f32; 3]) -> (f32, f32) {
    let top = from[1].max(to[1]) + apex(from, to);
    let up = (2.0 * GRAVITY * (top - from[1])).sqrt();
    let down = (2.0 * GRAVITY * (top - to[1])).sqrt();
    (up, (up + down) / GRAVITY)
}

/// A flight of a pad: feet leaving `from` at `velocity`, landing `duration` seconds later.
#[derive(Clone, Copy, Debug)]
struct Flight {
    from: [f32; 3],
    velocity: [f32; 3],
    duration: f32,
}

impl Flight {
    /// The height of its feet `t` seconds after the launch.
    fn feet_y(&self, t: f32) -> f32 {
        self.from[1] + self.velocity[1] * t - GRAVITY / 2.0 * t * t
    }

    /// The heights the feet of the flight pass at over the column `(x, z)`, near enough to it
    /// for the body to touch a block there, if they do.
    fn over(&self, x: i32, z: i32) -> Option<(f32, f32)> {
        let (vx, vz) = (self.velocity[0], self.velocity[2]);
        let speed2 = vx * vx + vz * vz;
        let (qx, qz) = (x as f32 + 0.5 - self.from[0], z as f32 + 0.5 - self.from[2]);
        let t = (qx * vx + qz * vz) / speed2;
        let (px, pz) = (qx - vx * t, qz - vz * t);
        // the body is 0.6 wide, the cell a block: their centres within 1.25 may touch
        if (px * px + pz * pz).sqrt() > 1.25 {
            return None;
        }
        let window = 1.3 / speed2.sqrt();
        let (t0, t1) = ((t - window).max(0.0), (t + window).min(self.duration));
        if t0 > t1 {
            return None;
        }
        let peak = self.velocity[1] / GRAVITY;
        let mut low = self.feet_y(t0).min(self.feet_y(t1));
        let mut high = self.feet_y(t0).max(self.feet_y(t1));
        if (t0..=t1).contains(&peak) {
            high = high.max(self.feet_y(peak));
        }
        low = low.min(high);
        Some((low, high))
    }
}

/// Every flight of the pads, with its duration.
fn flights() -> &'static [Flight] {
    static FLIGHTS: OnceLock<Vec<Flight>> = OnceLock::new();
    FLIGHTS.get_or_init(|| pads().iter().map(Pad::flight).collect())
}

/// The cell of feet at `feet`, a position in blocks.
fn cell_of(feet: [f32; 3]) -> (i32, i32, i32) {
    (
        feet[0].floor() as i32,
        feet[1].floor() as i32,
        feet[2].floor() as i32,
    )
}

/// The islet whose portal's zone holds feet at `feet`, if any.
pub fn portal_at(feet: [f32; 3]) -> Option<&'static Islet> {
    let (x, y, z) = cell_of(feet);
    ISLETS.iter().find(|islet| islet.zone_holds(x, y, z))
}

/// The islet whose frame feet at `feet` are near, if any.
pub fn islet_near(feet: [f32; 3]) -> Option<&'static Islet> {
    let (x, y, z) = cell_of(feet);
    ISLETS.iter().find(|islet| islet.near(x, y, z))
}

/// Whether feet at `feet` fell off the islands.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// A place of the Heart: its name is shown to the players near it, and over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The board of the daily challenges, and its Herald.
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

    /// The key of the label over it, in `data/lang/*.ron`, and its subtitle's.
    pub fn label_key(self) -> (&'static str, &'static str) {
        match self {
            Place::Board => ("lobby.label.board", "lobby.label.board_hint"),
            Place::Night => ("lobby.label.night", "lobby.label.night_hint"),
            Place::HallOfRecords => ("lobby.label.hall", "lobby.label.hall_hint"),
            Place::Workshop => ("lobby.label.workshop", "lobby.label.workshop_hint"),
            Place::FishersPontoon => ("lobby.label.fishing", "lobby.label.soon"),
            Place::TrialForge => ("lobby.label.trial", "lobby.label.soon"),
        }
    }

    /// The cell at its centre, and how far from it on x and z it is near.
    fn centre(self) -> ((i32, i32), i32) {
        match self {
            Place::Board => (BOARD, 3),
            Place::Night => (
                (NIGHT_HOST[0].floor() as i32, NIGHT_HOST[2].floor() as i32),
                2,
            ),
            Place::HallOfRecords => (HALL, 7),
            Place::Workshop => (WORKSHOP, 4),
            Place::FishersPontoon => (pontoon_end(), 3),
            Place::TrialForge => (TRIAL, 4),
        }
    }

    /// Where the label over it goes.
    pub fn label_at(self) -> [f32; 3] {
        let ((x, z), _) = self.centre();
        let h = match self {
            Place::HallOfRecords => 9.5,
            Place::TrialForge => 11.0,
            Place::Board => 6.5,
            _ => 5.5,
        };
        [x as f32 + 0.5, (SURFACE_Y + 1) as f32 + h, z as f32 + 0.5]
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

/// Where the feet of the host of Game Night stand, south-west of the crystal, on her stage.
pub const NIGHT_HOST: [f32; 3] = [-11.5, (SURFACE_Y + 1) as f32, 14.5];
/// The kind of mob of the host of Game Night.
pub const NIGHT_HOST_KIND: &str = "librarian";
/// Where the feet of the Artisan stand, the host of the Workshop: behind its counter, beside the
/// mannequin.
pub const WORKSHOP_HOST: [f32; 3] = [
    (WORKSHOP.0 + 1) as f32 + 0.5,
    (SURFACE_Y + 1) as f32,
    (WORKSHOP.1 - 1) as f32 + 0.5,
];
/// The kind of mob of the Artisan.
pub const WORKSHOP_HOST_KIND: &str = "shepherd";
/// Where the feet of the Archivist stand, the host of the Hall of Records, who opens the Carnet
/// des rivalités: at the east end of the aisle, by its entrance.
pub const HALL_HOST: [f32; 3] = [
    (HALL.0 + 5) as f32 + 0.5,
    (SURFACE_Y + 1) as f32,
    HALL.1 as f32 + 0.5,
];
/// The kind of mob of the Archivist.
pub const HALL_HOST_KIND: &str = "librarian";
/// Where the feet of the Herald stand, who opens the profile on the daily challenges: before
/// the board, on its south side.
pub const BOARD_HOST: [f32; 3] = [
    (BOARD.0 - 1) as f32 + 0.5,
    (SURFACE_Y + 1) as f32,
    (BOARD.1 + 3) as f32 + 0.5,
];
/// The kind of mob of the Herald.
pub const BOARD_HOST_KIND: &str = "fisher";

/// What a plinth of the Hall of Records shows: the record of a game, or the last crowned of a
/// Game Night.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallSlot {
    Record(&'static str),
    Crown,
}

/// The games of the plinths of the Hall: the back row (north, five) first, from the west, then
/// the front row (south, four).
pub const HALL_GAMES: [&str; 9] = [
    "floor", "course", "arena", "replica", "wall", "pass", "trapline", "descent", "bedwars",
];

/// The columns of the plinths of the records, from the Hall's centre: the back row, then the
/// front one.
const HALL_BACK_XS: [i32; 5] = [-4, -2, 0, 2, 4];
const HALL_FRONT_XS: [i32; 4] = [-3, -1, 1, 3];
/// The column of the plinth of the crowned, on the aisle (`z = 0`).
const HALL_CROWN: i32 = -5;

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
            // the back row looks south to the aisle, the front row north
            let (x, z, yaw) = match HALL_BACK_XS.get(i) {
                Some(&x) => (x, -2, 180.0),
                None => (HALL_FRONT_XS[i - HALL_BACK_XS.len()], 2, 0.0),
            };
            (feet(x, z), yaw, HallSlot::Record(game))
        })
        .collect();
    // the crowned looks east, down the aisle
    plinths.push((feet(HALL_CROWN, 0), 270.0, HallSlot::Crown));
    plinths
}

/// The centres of the Hall of Records (north-west), of the Workshop (east), of the board of the
/// challenges (south-east, near the spawn) and of the Trial Forge (north-east), on the Heart.
const HALL: (i32, i32) = (-21, -11);
const WORKSHOP: (i32, i32) = (21, 4);
const BOARD: (i32, i32) = (12, 15);
const TRIAL: (i32, i32) = (17, -11);
/// The angle of the Fisher's Pontoon, out over the north-east edge, and how far its platform is
/// from the centre.
const PONTOON_ANGLE: f32 = 290.0;
const PONTOON_END: f32 = 39.0;
/// The great trees of the Heart: the cells of the west-north corner of their trunks.
const TREES: [(i32, i32); 3] = [(-9, -22), (-24, 3), (-18, 21)];
/// The ponds whose streams pour off the edge, by their angle and their distance from the centre.
const PONDS: [(f32, f32); 2] = [(50.0, 25.0), (330.0, 26.0)];
/// How far across from its middle a stream and its fall go: three blocks wide.
const FALL_HALF: f32 = 1.6;
const POND: f32 = 2.6;

fn pontoon_end() -> (i32, i32) {
    let angle = PONTOON_ANGLE.to_radians();
    (
        (PONTOON_END * angle.cos()).round() as i32,
        (PONTOON_END * angle.sin()).round() as i32,
    )
}

/// The stages of the Heartcrystal: the rounds of the week from which each shows, its height and
/// its width at the base.
pub const CRYSTAL_STAGES: [u32; 5] = [0, 1, 10, 30, 80];
const CRYSTAL_HEIGHT: [i32; 5] = [7, 10, 14, 18, 23];
const CRYSTAL_WIDTH: [f32; 5] = [1.7, 2.1, 2.5, 2.9, 3.3];

/// The stage of the crystal for `rounds` rounds played this week.
pub fn crystal_stage(rounds: u32) -> usize {
    CRYSTAL_STAGES
        .iter()
        .rposition(|&from| rounds >= from)
        .unwrap_or(0)
}

/// The cells the crystal of any stage may take, over the basin: what a change of stage lays
/// again, each with what the new stage puts there (`Cell::Keep` for air).
pub fn crystal_cells(stage: usize) -> Vec<([i32; 3], Cell)> {
    let top = SURFACE_Y + CRYSTAL_HEIGHT[CRYSTAL_HEIGHT.len() - 1];
    let mut cells = Vec::new();
    for x in -4..4 {
        for z in -4..4 {
            if !in_basin(x, z) {
                continue;
            }
            for y in SURFACE_Y + 1..=top {
                cells.push(([x, y, z], crystal(stage, x, y, z).unwrap_or(Cell::Keep)));
            }
        }
    }
    cells
}

/// Where the label of the crystal goes over the crystal of `stage`.
pub fn crystal_label_at(stage: usize) -> [f32; 3] {
    let stage = stage.min(CRYSTAL_HEIGHT.len() - 1);
    [
        0.5,
        (SURFACE_Y + 1 + CRYSTAL_HEIGHT[stage]) as f32 + 2.5,
        0.5,
    ]
}

/// Whether the column `(x, z)` is in the basin of the crystal.
fn in_basin(x: i32, z: i32) -> bool {
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    fx * fx + fz * fz <= BASIN * BASIN
}

/// Whether the cell `(x, h, z)`, `h` over the basin's floor, is in the crystal of `stage`.
fn in_crystal(stage: usize, x: i32, h: i32, z: i32) -> bool {
    let height = CRYSTAL_HEIGHT[stage];
    if h < 0 || h >= height {
        return false;
    }
    let t = h as f32 / height as f32;
    // a facet juts out here and there, by the hash of the column
    let facet = if t > 0.3 {
        (hash(x, z, 31 + stage as u32) % 3) as f32 * 0.25 - 0.25
    } else {
        0.0
    };
    let radius = (CRYSTAL_WIDTH[stage] * (1.0 - t).powf(0.75) + facet).min(BASIN - 0.3);
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    (fx * fx + fz * fz).sqrt() <= radius
}

/// What the crystal of `stage` puts at `(x, y, z)`, if anything: a core of glowcrystal under a
/// shell of glass, pale blue turning white towards its tip, studded with light.
pub fn crystal(stage: usize, x: i32, y: i32, z: i32) -> Option<Cell> {
    let stage = stage.min(CRYSTAL_HEIGHT.len() - 1);
    let h = y - SURFACE_Y - 1;
    if !in_crystal(stage, x, h, z) {
        return None;
    }
    let inside =
        |dx: i32, dh: i32, dz: i32| (h + dh < 0) || in_crystal(stage, x + dx, h + dh, z + dz);
    let closed = inside(1, 0, 0)
        && inside(-1, 0, 0)
        && inside(0, 0, 1)
        && inside(0, 0, -1)
        && inside(0, 1, 0);
    Some(if closed || hash(x * 7 + h, z, 5).is_multiple_of(6) {
        Cell::Glowcrystal
    } else if (h as f32) < CRYSTAL_HEIGHT[stage] as f32 * 0.5 {
        Cell::StainedGlass(LIGHT_BLUE)
    } else {
        Cell::StainedGlass(WHITE)
    })
}

/// The box of cells the map fills, both corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    ([-REACH, VEIL_BOTTOM, -REACH], [REACH, TOP, REACH])
}

/// The flowers of the meadows, by the index of `Cell::Flower`.
pub const FLOWERS: [&str; 5] = ["tall_grass", "dandelion", "poppy", "heather", "fern"];

/// What a cell of the map holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cell {
    /// Left as the engine made it: the void's air.
    Keep,
    Grass,
    Dirt,
    Moss,
    Limestone,
    PolishedLimestone,
    ChiseledLimestone,
    /// The block the players appear on, and the centre of a jump pad.
    Gold,
    Glowcrystal,
    /// A small cluster of crystals, growing on a block.
    CrystalCluster,
    Water,
    Log,
    Leaves,
    AppleLeaves,
    /// A flower of `FLOWERS`, by its index.
    Flower(u8),
    Planks,
    Fence,
    Lantern,
    HangingLantern,
    IronBlock,
    DiamondBlock,
    /// A signal lamp, lit.
    Lamp,
    PressurePlate,
    Ram,
    /// A block of a colour of `COLOURS`, by its index.
    Wool(u8),
    Concrete(u8),
    Terracotta(u8),
    ColouredLantern(u8),
    StainedGlass(u8),
    Bedroll(u8),
}

impl Cell {
    /// The name of its block in the content, none for `Keep`.
    pub fn name(self) -> Option<String> {
        let dyed = |colour: u8, suffix: &str| format!("{}{suffix}", COLOURS[usize::from(colour)]);
        Some(match self {
            Cell::Keep => return None,
            Cell::Grass => "grass".into(),
            Cell::Dirt => "dirt".into(),
            Cell::Moss => "moss".into(),
            Cell::Limestone => "limestone".into(),
            Cell::PolishedLimestone => "polished_limestone".into(),
            Cell::ChiseledLimestone => "chiseled_limestone".into(),
            Cell::Gold => "gold_block".into(),
            Cell::Glowcrystal => "glowcrystal".into(),
            Cell::CrystalCluster => "crystal_cluster".into(),
            Cell::Water => "water".into(),
            Cell::Log => "oak_log".into(),
            Cell::Leaves => "oak_leaves".into(),
            Cell::AppleLeaves => "apple_leaves".into(),
            Cell::Flower(flower) => FLOWERS[usize::from(flower) % FLOWERS.len()].into(),
            Cell::Planks => "spruce_planks".into(),
            Cell::Fence => "fence".into(),
            Cell::Lantern => "lantern".into(),
            Cell::HangingLantern => "hanging_lantern".into(),
            Cell::IronBlock => "iron_block".into(),
            Cell::DiamondBlock => "diamond_block".into(),
            Cell::Lamp => "lit_signal_lamp".into(),
            Cell::PressurePlate => "pressure_plate".into(),
            Cell::Ram => "ram".into(),
            Cell::Wool(WHITE) => "wool".into(),
            Cell::Wool(colour) => dyed(colour, "_wool"),
            Cell::Concrete(colour) => dyed(colour, "_concrete"),
            Cell::Terracotta(colour) => dyed(colour, "_terracotta"),
            Cell::ColouredLantern(colour) => dyed(colour, "_lantern"),
            Cell::StainedGlass(colour) => dyed(colour, "_stained_glass"),
            // the red bedroll is the bedroll
            Cell::Bedroll(RED) => "bedroll".into(),
            Cell::Bedroll(colour) => dyed(colour, "_bedroll"),
        })
    }
}

/// A hash of a cell, for the patches of the ground, the flowers and the facets of the crystal.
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

/// The radius of the Heart's edge towards the angle `angle`: a circle with a few soft waves.
fn heart_edge(angle: f32) -> f32 {
    HEART + 1.6 * (3.0 * angle + 0.7).sin() + 1.0 * (5.0 * angle + 1.9).cos()
}

/// The radius of the edge of the islet of slot `slot` towards `angle`, from its centre.
fn islet_edge(slot: usize, angle: f32) -> f32 {
    let phase = slot as f32;
    ISLET + 1.0 * (3.0 * angle + phase).sin() + 0.6 * (5.0 * angle + 2.0 * phase).cos()
}

/// How far `(x, z)` is along the ray at `angle` from the centre, and how far across it
/// (positive towards greater angles).
fn ray(angle: f32, x: i32, z: i32) -> (f32, f32) {
    let (sin, cos) = angle.sin_cos();
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    (fx * cos + fz * sin, -fx * sin + fz * cos)
}

/// The meadow at `(x, z)`: grass, or now and then moss.
fn meadow(x: i32, z: i32) -> Cell {
    if hash(x, z, 3).is_multiple_of(23) {
        Cell::Moss
    } else {
        Cell::Grass
    }
}

/// What grows on the meadow at `(x, z)`, if anything: tall grass, flowers, a crystal now and then.
fn bloom(x: i32, z: i32) -> Option<Cell> {
    let roll = hash(x, z, 9) % 100;
    match roll {
        0..=7 => Some(Cell::Flower(0)),
        8..=10 => Some(Cell::Flower(1)),
        11..=13 => Some(Cell::Flower(2)),
        14..=15 => Some(Cell::Flower(3)),
        16..=17 => Some(Cell::Flower(4)),
        18 if hash(x, z, 10).is_multiple_of(3) => Some(Cell::CrystalCluster),
        _ => None,
    }
}

/// The underside of an island at `y`, `bottom` its lowest cell: dirt under the grass, limestone,
/// and moss and glowing crystal at its tip; `rim` how far inside its edge the column is.
fn underside(x: i32, y: i32, z: i32, top: i32, bottom: i32, rim: f32) -> Cell {
    if y <= bottom + 1 {
        return match hash(x, z, y as u32) % 5 {
            0 => Cell::Glowcrystal,
            1 | 2 => Cell::Moss,
            _ => Cell::Limestone,
        };
    }
    if rim < 1.2 && hash(x, z, y as u32 + 7).is_multiple_of(4) {
        return Cell::Moss;
    }
    if y >= top - 2 {
        return Cell::Dirt;
    }
    Cell::Limestone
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
/// path to Replica, round the west, to its end south by the path to The Pass.
const VOIE_FROM: f32 = 262.0;
const VOIE_TO: f32 = 99.0;
/// The height of its lowest ledges.
const VOIE_LOW: i32 = SURFACE_Y - 10;
/// The embers to find along it.
pub const EMBERS: usize = 12;

/// The ledges of La Voie du Vertige, in the order it is run: stepping stones of one to three
/// cells floating along the cliffs, a cell or two apart, going down from under the Heart's edge
/// and back up to it, twelve of them with an ember.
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
        let edge = heart_edge(angle);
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
    // down a block a ledge from under the edge, low along the cliffs, and up a block a ledge
    // to a step under the edge at the end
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

/// Which part of the map a column is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Heart,
    Islet,
    Void,
}

/// What lies in the column `(x, z)`, worked out once for all its cells.
pub struct Column {
    x: i32,
    z: i32,
    /// The distance from the centre.
    distance: f32,
    /// The Heart's edge towards the column.
    edge: f32,
    /// The islet of the column's angle on the ring, the column's distance from its centre, the
    /// islet's edge towards it, and the column in its frame.
    islet: &'static Islet,
    from_islet: f32,
    islet_edge: f32,
    local: (i32, i32),
    area: Area,
    /// The block at the top of its island, `Keep` off the islands.
    top: Cell,
    /// The ledges of La Voie du Vertige in the column, by their height.
    ledges: Vec<(i32, bool)>,
    /// The heights the flights of the pads pass at over the column: what stands there is left
    /// out, so that they fly clear.
    flights: Vec<(f32, f32)>,
}

impl Column {
    /// The column `(x, z)`.
    pub fn at(x: i32, z: i32) -> Self {
        let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
        let distance = (fx * fx + fz * fz).sqrt();
        let angle = fz.atan2(fx);
        let degrees = angle.to_degrees().rem_euclid(360.0);
        let slot = ((270.0 - degrees) / 40.0).round().rem_euclid(9.0) as usize;
        let islet = &ISLETS[slot % ISLETS.len()];
        let (cx, cz) = islet.centre();
        let (ix, iz) = (fx - cx as f32 - 0.5, fz - cz as f32 - 0.5);
        let from_islet = (ix * ix + iz * iz).sqrt();
        let islet_edge = islet_edge(slot, iz.atan2(ix));
        let edge = heart_edge(angle);
        let area = if distance <= edge {
            Area::Heart
        } else if from_islet <= islet_edge {
            Area::Islet
        } else {
            Area::Void
        };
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
        let flights = if area == Area::Void && distance > edge + 8.0 {
            // nothing stands in the void but the ledges, the pontoon and the falls
            Vec::new()
        } else {
            flights()
                .iter()
                .filter_map(|flight| flight.over(x, z))
                .collect()
        };
        let mut column = Column {
            x,
            z,
            distance,
            edge,
            islet,
            from_islet,
            islet_edge,
            local: islet.local(x, z),
            area,
            top: Cell::Keep,
            ledges,
            flights,
        };
        column.top = match area {
            Area::Heart => column.heart_top(),
            Area::Islet => column.islet_top(),
            Area::Void => Cell::Keep,
        };
        column
    }

    /// Whether a flight passes through the cell at `y`.
    fn in_flight(&self, y: i32) -> bool {
        let y = y as f32;
        self.flights
            .iter()
            .any(|&(low, high)| y + 1.0 > low - 0.2 && y < high + 2.0)
    }

    /// What the map puts at the height `y` of the column.
    pub fn cell(&self, y: i32) -> Cell {
        if let Some(cell) = self.voie_cell(y) {
            return cell;
        }
        match self.area {
            Area::Heart => self.heart_cell(y),
            Area::Islet => self.islet_cell(y),
            Area::Void => self.void_cell(y),
        }
    }

    fn voie_cell(&self, y: i32) -> Option<Cell> {
        self.ledges.iter().find_map(|&(top, ember)| {
            if y == top {
                Some(Cell::Moss)
            } else if y == top - 1 {
                Some(Cell::Limestone)
            } else if ember && y == top + 1 {
                Some(Cell::ColouredLantern(ORANGE))
            } else {
                None
            }
        })
    }

    /// The Heart.
    fn heart_cell(&self, y: i32) -> Cell {
        let (x, z) = (self.x, self.z);
        let h = y - SURFACE_Y;
        if h > 0 {
            if let Some(cell) = self.heart_building(h) {
                return cell;
            }
            if h == 1 && self.top == Cell::Grass && !self.in_flight(y) {
                if let Some(cell) = bloom(x, z) {
                    return cell;
                }
            }
            return Cell::Keep;
        }
        if h == 0 {
            return self.top;
        }
        let rim = self.edge - self.distance;
        // the cliffs under the edge, and the great cone under the centre, into the clouds
        let bottom = if rim < 2.0 {
            SURFACE_Y - 5 - (hash(x, z, 1) % 3) as i32
        } else {
            let depth = (rim - 2.0) / (self.edge - 2.0);
            SURFACE_Y - 7 - (26.0 * depth.powf(0.8)) as i32 - (hash(x, z, 2) % 3) as i32
        };
        if y < bottom {
            return Cell::Keep;
        }
        if self.top == Cell::Water && h == -1 {
            return Cell::Limestone;
        }
        underside(x, y, z, SURFACE_Y, bottom, rim)
    }

    /// The top of the Heart: the basin of the crystal, the dais, the plaza, the paths of white
    /// stone and gold to the pads, the pads, the ponds and their streams, and the meadow.
    fn heart_top(&self) -> Cell {
        let (x, z) = (self.x, self.z);
        let distance = self.distance;
        if distance <= BASIN {
            return Cell::Glowcrystal;
        }
        if distance <= BASIN_RIM {
            return Cell::ChiseledLimestone;
        }
        if (x, z) == (SPAWN[0].floor() as i32, SPAWN[2].floor() as i32) {
            return Cell::Gold;
        }
        if distance <= DAIS {
            return Cell::PolishedLimestone;
        }
        if distance <= DAIS + 0.8 {
            return Cell::Gold;
        }
        if let Some(cell) = pad_cell(x, SURFACE_Y, z) {
            return cell;
        }
        if distance <= PLAZA {
            // rays of gold from the dais toward each islet
            let ray_of_gold = (0..ISLETS.len()).any(|slot| {
                let (along, across) = ray(slot_angle(slot), x, z);
                along > 0.0 && across.abs() <= 0.5
            });
            return if ray_of_gold {
                Cell::Gold
            } else {
                Cell::PolishedLimestone
            };
        }
        if distance <= PLAZA_RING {
            return Cell::ChiseledLimestone;
        }
        for (degrees, from) in PONDS {
            let angle = degrees.to_radians();
            let (cx, cz) = (from * angle.cos(), from * angle.sin());
            let (dx, dz) = (x as f32 + 0.5 - cx, z as f32 + 0.5 - cz);
            let (along, across) = ray(angle, x, z);
            if (dx * dx + dz * dz).sqrt() <= POND || (along >= from && across.abs() <= FALL_HALF) {
                return Cell::Water;
            }
            if (dx * dx + dz * dz).sqrt() <= POND + 1.0
                || (along >= from && across.abs() <= FALL_HALF + 1.0)
            {
                return Cell::PolishedLimestone;
            }
        }
        for slot in 0..ISLETS.len() {
            let (along, across) = ray(slot_angle(slot), x, z);
            if along > 0.0 && along <= HEART_PAD + 1.5 && across.abs() <= 1.1 {
                return if across.abs() <= 0.5 && (along.floor() as i32).rem_euclid(4) == 0 {
                    Cell::Gold
                } else {
                    Cell::PolishedLimestone
                };
            }
        }
        let (along, across) = ray(PONTOON_ANGLE.to_radians(), x, z);
        if along > PLAZA_RING && across.abs() <= 1.1 {
            return Cell::Planks;
        }
        let paved = [(HALL, 7, 5), (WORKSHOP, 3, 3), (TRIAL, 4, 1), (BOARD, 2, 3)]
            .iter()
            .any(|&((cx, cz), rx, rz)| (x - cx).abs() <= rx && (z - cz).abs() <= rz);
        if paved {
            return Cell::PolishedLimestone;
        }
        let (nx, nz) = (NIGHT_HOST[0].floor() as i32, NIGHT_HOST[2].floor() as i32);
        if (x - nx).abs() <= 2 && (z - nz).abs() <= 2 {
            return if (x - nx).abs() == 2 || (z - nz).abs() == 2 {
                Cell::Concrete(YELLOW)
            } else {
                Cell::PolishedLimestone
            };
        }
        meadow(x, z)
    }

    /// What stands on the Heart, `h` over its top: the crystal and its rim, the lantern posts of
    /// the plaza and of the paths, the trees, the stand of the host of Game Night, the board, the
    /// Hall of Records, the Workshop and the Trial Forge.
    fn heart_building(&self, h: i32) -> Option<Cell> {
        let (x, z) = (self.x, self.z);
        let y = SURFACE_Y + h;
        if let Some(cell) = crystal(0, x, y, z) {
            return Some(cell);
        }
        // the basin's rim, with a crystal at each quarter
        if (BASIN..=BASIN_RIM).contains(&self.distance) {
            let quarter = (x == 0 || z == 0) && (x.abs() == 4 || z.abs() == 4);
            return match h {
                1 => Some(Cell::ChiseledLimestone),
                2 if quarter => Some(Cell::CrystalCluster),
                _ => None,
            };
        }
        if self.in_flight(y) {
            return None;
        }
        // the lantern posts of the plaza's ring, between the paths, but the one behind the spawn
        let spawn = (SPAWN[0].floor() as i32, SPAWN[2].floor() as i32);
        for post in 0..ISLETS.len() {
            let angle = slot_angle(post) + 20f32.to_radians();
            let (px, pz) = (
                (PLAZA_RING * angle.cos()).floor() as i32,
                (PLAZA_RING * angle.sin()).floor() as i32,
            );
            let by_spawn = (px - spawn.0).abs() <= 2 && (pz - spawn.1).abs() <= 2;
            if (x, z) == (px, pz) && !by_spawn {
                return post_cell(h, WHITE);
            }
        }
        // posts of the colour of each islet along its path
        for (slot, islet) in ISLETS.iter().enumerate() {
            let (along, across) = ray(slot_angle(slot), x, z);
            let at_post = [17.0, 23.0].iter().any(|&r| (along - r).abs() < 0.5);
            if at_post && (across.abs() - 2.0).abs() < 0.5 {
                return post_cell(h, islet.colour);
            }
        }
        // the host of Game Night stands between two posts of gold lanterns
        let (hx, hz) = (NIGHT_HOST[0].floor() as i32, NIGHT_HOST[2].floor() as i32);
        if z == hz - 1 && (x == hx - 2 || x == hx + 2) {
            return post_cell(h, YELLOW);
        }
        for (tx, tz) in TREES {
            if let Some(cell) = tree(x - tx, h, z - tz) {
                return Some(cell);
            }
        }
        board(x - BOARD.0, h, z - BOARD.1)
            .or_else(|| hall(x - HALL.0, h, z - HALL.1))
            .or_else(|| workshop(x - WORKSHOP.0, h, z - WORKSHOP.1))
            .or_else(|| trial_forge(x - TRIAL.0, h, z - TRIAL.1))
    }

    /// Off the islands: the great trees' crowns over the edge, the Fisher's Pontoon, and the
    /// falls of the streams.
    fn void_cell(&self, y: i32) -> Cell {
        let h = y - SURFACE_Y;
        if self.distance < self.edge + 6.0 && h > 0 && !self.in_flight(y) {
            for (tx, tz) in TREES {
                if let Some(cell) = tree(self.x - tx, h, self.z - tz) {
                    return cell;
                }
            }
        }
        if let Some(cell) = self.pontoon_cell(h) {
            return cell;
        }
        for (degrees, _) in PONDS {
            let (along, across) = ray(degrees.to_radians(), self.x, self.z);
            if along >= self.edge
                && along <= self.edge + 1.5
                && across.abs() <= FALL_HALF
                && (VEIL_TOP + 1..=SURFACE_Y).contains(&y)
            {
                return Cell::Water;
            }
        }
        Cell::Keep
    }

    /// The Fisher's Pontoon: a deck of planks from the Heart out over the edge, to a platform with
    /// lanterns, where the fishing will be.
    fn pontoon_cell(&self, h: i32) -> Option<Cell> {
        let (along, across) = ray(PONTOON_ANGLE.to_radians(), self.x, self.z);
        let platform =
            (PONTOON_END - 2.5..=PONTOON_END + 2.5).contains(&along) && across.abs() <= 2.6;
        let walk = (PLAZA_RING..PONTOON_END).contains(&along) && across.abs() <= 1.1;
        if !(platform || walk) {
            return None;
        }
        let corner = platform && along > PONTOON_END + 1.5 && across.abs() > 1.6;
        match h {
            0 => Some(Cell::Planks),
            -1 if platform || (along.floor() as i32).rem_euclid(4) == 0 => Some(Cell::Log),
            1 | 2 if corner => Some(Cell::Fence),
            3 if corner => Some(Cell::ColouredLantern(YELLOW)),
            _ => None,
        }
    }

    /// An islet of the ring.
    fn islet_cell(&self, y: i32) -> Cell {
        let islet = self.islet;
        let top = islet.top();
        let h = y - top;
        let (along, across) = self.local;
        if let Some(cell) = frame(islet, along, across, h) {
            return cell;
        }
        if let Some(cell) = signature_below(islet, along, across, h) {
            return cell;
        }
        if h > 0 {
            if self.in_flight(y) {
                return Cell::Keep;
            }
            if let Some(cell) = islet_building(islet, along, across, h, self.x, self.z) {
                return cell;
            }
            if h == 1 && self.top == Cell::Grass {
                if let Some(cell) = bloom(self.x, self.z) {
                    return cell;
                }
            }
            return Cell::Keep;
        }
        if h == 0 {
            return self.top;
        }
        let rim = self.islet_edge - self.from_islet;
        let depth = 3.0 + 20.0 * (rim / self.islet_edge).max(0.0).powf(0.7);
        let bottom = top - depth as i32 - (hash(self.x, self.z, 4) % 2) as i32;
        if y < bottom {
            return Cell::Keep;
        }
        underside(self.x, y, self.z, top, bottom, rim)
    }

    /// The top of an islet: its pads, the plaza before its frame, its paths to the pads, the
    /// stand of its host, its signature's ground and its meadow.
    fn islet_top(&self) -> Cell {
        let islet = self.islet;
        let (along, across) = self.local;
        if let Some(cell) = pad_cell(self.x, islet.top(), self.z) {
            return cell;
        }
        let (host_along, host_across) = islet.host_cell();
        if (along - host_along).abs() <= 1 && (across - host_across).abs() <= 1 {
            return if (along, across) == (host_along, host_across) {
                Cell::Gold
            } else {
                Cell::PolishedLimestone
            };
        }
        // the plaza before the frame, and its steps under it
        if (FRAME_ALONG - 5..FRAME_ALONG).contains(&along) && across.abs() <= 4 {
            let border = along == FRAME_ALONG - 5 || across.abs() == 4;
            return if border {
                Cell::ChiseledLimestone
            } else {
                Cell::PolishedLimestone
            };
        }
        if along == FRAME_ALONG && across.abs() <= 4 {
            return Cell::ChiseledLimestone;
        }
        if let Some(cell) = signature_ground(islet, along, across) {
            return cell;
        }
        // the paths from the plaza to each pad and landing
        let plaza = islet.point((FRAME_ALONG - 3) as f32, 0.0, 0.0);
        let on_path = pads().iter().any(|pad| {
            let cell = if pad.on == Isle::Islet(islet.slot()) {
                pad.at
            } else if pad.to == Isle::Islet(islet.slot()) {
                pad.landing
            } else {
                return false;
            };
            segment_distance(
                [self.x as f32 + 0.5, self.z as f32 + 0.5],
                [plaza[0], plaza[2]],
                [cell[0] as f32 + 0.5, cell[2] as f32 + 0.5],
            ) <= 1.0
        });
        if on_path {
            return Cell::PolishedLimestone;
        }
        meadow(self.x, self.z)
    }
}

/// The distance of the point `p` from the segment from `a` to `b`, on x and z.
fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let length2 = dx * dx + dz * dz;
    let t = if length2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (px, pz) = (a[0] + dx * t - p[0], a[1] + dz * t - p[1]);
    (px * px + pz * pz).sqrt()
}

/// The block of the 3 by 3 of a pad at `(x, y, z)`, the top of its island, if one is there: a
/// gold block in a ring of the colour of where it sends, with glowing corners.
fn pad_cell(x: i32, y: i32, z: i32) -> Option<Cell> {
    let pad = pad_of(x, y, z)?;
    Some(match ((x - pad.at[0]).abs(), (z - pad.at[2]).abs()) {
        (0, 0) => Cell::Gold,
        (1, 1) => Cell::Glowcrystal,
        _ => Cell::Concrete(pad.to.colour()),
    })
}

/// A post of a lantern of `colour`, `h` over the ground.
fn post_cell(h: i32, colour: u8) -> Option<Cell> {
    match h {
        1 | 2 => Some(Cell::Fence),
        3 if colour == WHITE => Some(Cell::Lantern),
        3 => Some(Cell::ColouredLantern(colour)),
        _ => None,
    }
}

/// What the map puts at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    Column::at(x, z).cell(y)
}

/// A great tree, `(x, z)` from the west-north corner of its trunk of two by two and `h` over
/// the ground: a crown of oak and apple leaves, with lanterns hanging under it.
fn tree(x: i32, h: i32, z: i32) -> Option<Cell> {
    if !(-6..=7).contains(&x) || !(-6..=7).contains(&z) || !(1..=15).contains(&h) {
        return None;
    }
    if (0..=1).contains(&x) && (0..=1).contains(&z) && h <= 10 {
        return Some(Cell::Log);
    }
    let leaf = |x: i32, h: i32, z: i32| {
        let (dx, dh, dz) = (x as f32 - 0.5, h as f32 - 11.0, z as f32 - 0.5);
        let wobble = (hash(x, z, h as u32 + 40) % 3) as f32 * 0.3;
        (dx * dx + dz * dz) / 30.0 + dh * dh / 11.0 <= 1.0 - wobble * 0.15
    };
    if leaf(x, h, z) {
        return Some(if hash(x, z, h as u32 + 50).is_multiple_of(4) {
            Cell::AppleLeaves
        } else {
            Cell::Leaves
        });
    }
    let (dx, dz) = (x as f32 - 0.5, z as f32 - 0.5);
    if leaf(x, h + 1, z) && (dx * dx + dz * dz) > 6.0 && hash(x, z, 60).is_multiple_of(5) {
        return Some(Cell::HangingLantern);
    }
    None
}

/// The board of the daily challenges, `(x, z)` from its centre: a panel facing west to the
/// spawn, framed by columns of white stone under a lintel of gold.
fn board(x: i32, h: i32, z: i32) -> Option<Cell> {
    if x != 1 || z.abs() > 2 {
        return None;
    }
    let side = z.abs() == 2;
    match h {
        1..=4 if side => Some(Cell::PolishedLimestone),
        2..=4 => Some(Cell::Planks),
        1 => Some(Cell::ChiseledLimestone),
        5 => Some(Cell::Gold),
        6 if z == 0 => Some(Cell::ColouredLantern(YELLOW)),
        _ => None,
    }
}

/// The Hall of Records, `(x, z)` from its centre: a temple of white stone, its columns under a
/// roof of glass framed in gold, the plinths of the records in two rows facing the aisle, and the
/// plinth of gold of the crowned at its west end; the server stands the statues on them
/// (`network::set_hall`).
fn hall(x: i32, h: i32, z: i32) -> Option<Cell> {
    if x.abs() > 6 || z.abs() > 4 {
        return None;
    }
    let column = x.abs() % 4 == 2 && z.abs() == 4 || (x.abs() == 6 && z.abs() == 4);
    if column && (1..=5).contains(&h) {
        return Some(if h == 1 || h == 5 {
            Cell::ChiseledLimestone
        } else {
            Cell::Limestone
        });
    }
    if h == 6 {
        return Some(if x.abs() == 6 || z.abs() == 4 {
            Cell::Gold
        } else {
            Cell::StainedGlass(WHITE)
        });
    }
    if h == 7 && x == 0 && z == 0 {
        return Some(Cell::ColouredLantern(YELLOW));
    }
    let plinth = (z == -2 && HALL_BACK_XS.contains(&x)) || (z == 2 && HALL_FRONT_XS.contains(&x));
    if h == 1 && plinth {
        return Some(Cell::ChiseledLimestone);
    }
    if h == 1 && (x, z) == (HALL_CROWN, 0) {
        return Some(Cell::Gold);
    }
    None
}

/// The Workshop, `(x, z)` from its centre: a counter facing west under a striped awning, and a
/// mannequin.
fn workshop(x: i32, h: i32, z: i32) -> Option<Cell> {
    if !(-2..=2).contains(&x) || z.abs() > 2 {
        return None;
    }
    let post = x.abs() == 2 && z.abs() == 2;
    match h {
        1 if x == -1 && z.abs() < 2 => Some(Cell::Planks),
        1..=3 if post => Some(Cell::Fence),
        4 => Some(Cell::Wool(if (z + 2) % 2 == 0 { ORANGE } else { WHITE })),
        1 | 2 if x == 1 && z == 1 => Some(Cell::Wool(LIGHT_BLUE)),
        3 if x == 1 && z == 1 => Some(Cell::Wool(WHITE)),
        _ => None,
    }
}

/// The Trial Forge, `(x, z)` from its centre: an arch of white stone sealed with glass, the
/// portal of the experimental modes to come.
fn trial_forge(x: i32, h: i32, z: i32) -> Option<Cell> {
    if z != 0 || x.abs() > 3 {
        return None;
    }
    match (x.abs(), h) {
        (3, 1..=7) => Some(Cell::PolishedLimestone),
        (2, 1..=5) | (0..=2, 6) => Some(Cell::Concrete(PURPLE)),
        (0..=1, 1..=5) => Some(Cell::StainedGlass(PURPLE)),
        (0..=3, 7) => Some(Cell::ChiseledLimestone),
        (0, 8) => Some(Cell::Glowcrystal),
        _ => None,
    }
}

/// The frame of an islet's portal, `h` over its top: two great pillars of white stone, an inner
/// trim of the mode's colour round the opening, a lintel, a pediment of gold crowned with a
/// glowing gem, and lanterns of its colour on the pillars.
fn frame(islet: &Islet, along: i32, across: i32, h: i32) -> Option<Cell> {
    if (along - FRAME_ALONG).abs() > 1 || across.abs() > 5 || !(1..=13).contains(&h) {
        return None;
    }
    let c = across.abs();
    let front = along == FRAME_ALONG;
    // the pillars are three deep, the rest of the frame one
    if !front {
        return match (c, h) {
            (4..=5, 1..=9) => Some(if h == 1 || h == 9 {
                Cell::ChiseledLimestone
            } else {
                Cell::PolishedLimestone
            }),
            _ => None,
        };
    }
    let opening = OPENING_HALF;
    match (c, h) {
        (0..=2, 1..=7) => Some(Cell::Keep),
        (3, 1..=8) | (0..=2, 8) => Some(Cell::Concrete(islet.colour)),
        (4..=5, 1..=9) => Some(if h == 1 || h == 9 {
            Cell::ChiseledLimestone
        } else {
            Cell::PolishedLimestone
        }),
        (0..=3, 9) => Some(Cell::ChiseledLimestone),
        (5, 10) => Some(Cell::ColouredLantern(islet.colour)),
        (0..=3, 10) => Some(Cell::Gold),
        (0..=1, 11) => Some(Cell::Gold),
        (0, 12) => Some(Cell::Glowcrystal),
        (0, 13) => Some(Cell::ColouredLantern(islet.colour)),
        _ if c <= opening => Some(Cell::Keep),
        _ => None,
    }
}

/// What stands on an islet, `h` over its top: its host's posts, and its signature.
fn islet_building(islet: &Islet, along: i32, across: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    let (host_along, host_across) = islet.host_cell();
    if (along - host_along).abs() == 2 && across == host_across {
        return post_cell(h, islet.colour);
    }
    signature(islet, along, across, h, x, z)
}

/// The ground an islet's signature lays on its top, if any.
fn signature_ground(islet: &Islet, along: i32, across: i32) -> Option<Cell> {
    let (a, c) = (along - 7, across);
    let r = ((a * a + c * c) as f32).sqrt();
    match islet.game {
        // the pitch of The Pass, its lines of white
        "pass" => {
            if !(2..=13).contains(&along) || c.abs() > 5 {
                return None;
            }
            let line =
                along == 2 || along == 13 || c.abs() == 5 || along == 7 || (r - 2.5).abs() < 0.5;
            Some(if line {
                Cell::Concrete(WHITE)
            } else {
                Cell::Grass
            })
        }
        // the floor of The Cage
        "arena" if r <= 6.5 => Some(if a == 0 || c == 0 {
            Cell::Concrete(RED)
        } else {
            Cell::PolishedLimestone
        }),
        // the corridor of Trapline, its pit glowing with crystals
        "trapline" if (1..=13).contains(&along) && c.abs() <= 1 => Some(match along {
            6 | 7 => Cell::Keep,
            _ => Cell::PolishedLimestone,
        }),
        // the shaft of The Descent and its rim
        "descent" if r <= 3.0 => Some(Cell::Keep),
        "descent" if r <= 4.5 => Some(Cell::ChiseledLimestone),
        _ => None,
    }
}

/// What an islet's signature puts at or under its top, `h` over it, where it digs into it: the
/// pit of Trapline and the shaft of The Descent.
fn signature_below(islet: &Islet, along: i32, across: i32, h: i32) -> Option<Cell> {
    if h > 0 {
        return None;
    }
    let (a, c) = (along - 7, across);
    match islet.game {
        "trapline" if (6..=7).contains(&along) && c.abs() <= 1 => match h {
            0 => Some(Cell::Keep),
            -1 => Some(Cell::Glowcrystal),
            _ => None,
        },
        "descent" => descent_shaft(a, c, h),
        _ => None,
    }
}

/// The depth of the shaft of The Descent, and the steps of its stair per turn.
const SHAFT_DEPTH: i32 = 13;
const SHAFT_STEPS: i32 = 12;

/// The shaft of The Descent, `(a, c)` from its centre and `h` over the islet's top (`h <= 0`):
/// a well of white stone banded with purple and studded with light, a stair winding down its
/// wall, and a floor of glowing crystal at its bottom.
fn descent_shaft(a: i32, c: i32, h: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    if r > 4.5 || h < -SHAFT_DEPTH - 2 {
        return None;
    }
    let floor = -SHAFT_DEPTH - 1;
    if r > 3.0 {
        if h == 0 {
            return None;
        }
        return Some(if h <= floor {
            Cell::Limestone
        } else if h % 4 == -2 {
            Cell::Concrete(PURPLE)
        } else if hash(a, c, h as u32 + 70).is_multiple_of(7) {
            Cell::Glowcrystal
        } else {
            Cell::Limestone
        });
    }
    if h <= floor {
        return Some(Cell::Glowcrystal);
    }
    // a step every 30 degrees, a block lower each, against the wall
    if r >= 1.2 {
        let degrees = (c as f32 + 0.5)
            .atan2(a as f32 + 0.5)
            .to_degrees()
            .rem_euclid(360.0);
        let step = (degrees / (360.0 / SHAFT_STEPS as f32)) as i32;
        if h == -1 - step {
            return Some(Cell::PolishedLimestone);
        }
        if h == -1 - step - SHAFT_STEPS + 1 && step == 0 {
            return Some(Cell::PolishedLimestone);
        }
    }
    if h == floor + 1 && hash(a, c, 80).is_multiple_of(3) {
        return Some(Cell::CrystalCluster);
    }
    Some(Cell::Keep)
}

/// The signature of an islet, `h` over its top (`h >= 1`), `along` and `across` from its centre:
/// what tells its mode from afar.
fn signature(islet: &Islet, along: i32, across: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    let (a, c) = (along - 7, across);
    match islet.game {
        "replica" => replica(along - 8, across, h),
        "floor" => collapse(a, c, h, x, z),
        "course" => maze(a, c, h),
        "wall" => wall(along, across, h),
        "pass" => pitch(along, across, h, x, z),
        "arena" => cage(a, c, h),
        "trapline" => trapline(along, across, h),
        "descent" => descent(a, c, h),
        "bedwars" => bedwars(along, across, h),
        _ => None,
    }
}

/// Replica: a giant of blocks half built, facing the Heart, scaffolds on its unfinished side,
/// and cubes of colour floating around it, `(a, c)` from the centre of its body.
fn replica(a: i32, c: i32, h: i32) -> Option<Cell> {
    // the floating cubes
    for (ca, cc, ch, colour) in [(-4, -8, 14, PINK), (2, -9, 9, LIGHT_BLUE), (4, 9, 19, LIME)] {
        if (0..2).contains(&(a - ca)) && (0..2).contains(&(c - cc)) && (0..2).contains(&(h - ch)) {
            return Some(Cell::Concrete(colour));
        }
    }
    let body = match (a, c.abs(), h) {
        // the head, its eyes on the front, its hair
        (-2, 1, 15) => Some(Cell::Concrete(BLACK)),
        (-2..=1, 0..=2, 17) => Some(Cell::Concrete(BROWN)),
        (-2..=1, 0..=2, 13..=16) => Some(Cell::Terracotta(WHITE)),
        // the shirt and the arms
        (-1..=1, 0..=3, 7..=12) => Some(Cell::Concrete(YELLOW)),
        (-1..=1, 4..=5, 7..=12) => Some(if h <= 8 {
            Cell::Terracotta(WHITE)
        } else {
            Cell::Concrete(YELLOW)
        }),
        // the legs and the boots
        (-1..=1, 1..=2, 1..=2) => Some(Cell::Concrete(BROWN)),
        (-1..=1, 1..=2, 3..=6) => Some(Cell::Concrete(BLUE)),
        _ => None,
    };
    // its right half is still being built, from the shoulders up
    let unfinished = c > 0 && h >= 10 && !hash(a, c, h as u32 + 90).is_multiple_of(3);
    if let Some(cell) = body {
        if !unfinished {
            return Some(cell);
        }
    }
    // the scaffold on its right
    let post = (a == -3 || a == 3) && (c == 3 || c == 7);
    if post && h <= 18 {
        return Some(Cell::Fence);
    }
    let deck = [6, 12, 18].contains(&h) && (-3..=3).contains(&a) && (3..=7).contains(&c);
    if deck && (a.abs() == 3 || c == 3 || c == 7) {
        return Some(Cell::Planks);
    }
    None
}

/// Collapse: floors of colour floating one over the other, crumbling, with their fallen blocks
/// under them, `(a, c)` from their centre.
fn collapse(a: i32, c: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    for (floor, radius, colour) in [
        (4, 5.5, LIGHT_BLUE),
        (8, 4.5, WHITE),
        (12, 3.5, PINK),
        (16, 2.5, YELLOW),
    ] {
        if h == floor && r <= radius {
            let crumbled = hash(x, z, floor as u32).is_multiple_of(5)
                || (r > radius - 1.2 && hash(x, z, floor as u32 + 1).is_multiple_of(3));
            return (!crumbled).then_some(Cell::Concrete(colour));
        }
        let fallen = h == floor - 2 - (hash(x, z, floor as u32 + 2) % 2) as i32;
        if fallen && r <= radius && hash(x, z, floor as u32 + 3).is_multiple_of(17) {
            return Some(Cell::Concrete(colour));
        }
    }
    None
}

/// The steps of the parkour of The Maze, round a column: where each stands, `(a, c)` from the
/// column and its top `h` over the islet's top. The last is the middle of a landing of 3 by 3.
pub fn maze_steps() -> Vec<(i32, i32, i32)> {
    let mut steps: Vec<(i32, i32, i32)> = Vec::new();
    for k in 0..15 {
        let angle = (200.0 + 34.0 * k as f32).to_radians();
        let (a, c) = (
            (5.0 * angle.cos()).round() as i32,
            (5.0 * angle.sin()).round() as i32,
        );
        let h = 1 + k * 3 / 4;
        steps.push((a, c, h));
    }
    steps
}

/// The Maze: a parkour in the air, steps of lime and white winding up round a column of white
/// stone to a landing of gold with a lantern on its corner, `(a, c)` from the column.
fn maze(a: i32, c: i32, h: i32) -> Option<Cell> {
    let steps = maze_steps();
    let &(la, lc, lh) = steps.last()?;
    if (a - la).abs() <= 1 && (c - lc).abs() <= 1 {
        if h == lh {
            return Some(if (a, c) == (la, lc) {
                Cell::Gold
            } else {
                Cell::Concrete(LIME)
            });
        }
        if h == lh + 1 && (a, c) == (la + 1, lc + 1) {
            return Some(Cell::ColouredLantern(LIME));
        }
    }
    for (k, &(sa, sc, sh)) in steps.iter().enumerate() {
        if (a, c, h) == (sa, sc, sh) {
            return Some(Cell::Concrete(if k % 2 == 0 { LIME } else { WHITE }));
        }
    }
    if (a, c) == (0, 0) && h <= 9 {
        return Some(if h == 9 {
            Cell::Glowcrystal
        } else {
            Cell::PolishedLimestone
        });
    }
    None
}

/// The holes of the wall of The Wall, by their shape: cells `(across, h)` of each.
fn wall_hole(across: i32, h: i32) -> bool {
    // a figure, walked through
    let figure = (-7..=-6).contains(&across) && (1..=3).contains(&h);
    let figure_head = across == -7 && h == 4 || across == -6 && h == 4;
    // a cross
    let cross = (across == 0 && (6..=8).contains(&h)) || (h == 7 && across.abs() <= 1);
    // an L
    let l = (across == 5 && (3..=6).contains(&h)) || (h == 3 && (5..=7).contains(&across));
    // a star
    let star = (across == -3 && (10..=12).contains(&h)) || (h == 11 && (-4..=-2).contains(&across));
    // a square, high
    let square = (4..=5).contains(&across) && (10..=11).contains(&h);
    figure || figure_head || cross || l || star || square
}

/// The Wall: a giant wall of white across the back of the islet, framed in orange, with holes of
/// every shape, one a figure to walk through.
fn wall(along: i32, across: i32, h: i32) -> Option<Cell> {
    if along != 9 || across.abs() > 10 || h > 13 {
        return None;
    }
    if wall_hole(across, h) {
        return None;
    }
    Some(if across.abs() == 10 || h == 13 || h % 4 == 1 && h > 1 {
        Cell::Concrete(ORANGE)
    } else {
        Cell::Concrete(WHITE)
    })
}

/// The Pass: the goals at both ends of the pitch, and a giant ball floating over its middle.
fn pitch(along: i32, across: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    if (along == 2 || along == 13) && across.abs() <= 2 {
        return match (across.abs(), h) {
            (2, 1..=3) | (0..=2, 3) => Some(Cell::Concrete(WHITE)),
            _ => None,
        };
    }
    let (a, c, dh) = (along as f32 - 7.5, across as f32, h as f32 - 8.0);
    if (a * a + c * c + dh * dh).sqrt() <= 2.6 {
        return Some(if hash(x, z, h as u32 + 100).is_multiple_of(4) {
            Cell::Concrete(PINK)
        } else {
            Cell::Concrete(WHITE)
        });
    }
    None
}

/// The Cage: a ring of bars round a floor, its gate toward the Heart, red posts and a red ring
/// on them, and two red arches over it, `(a, c)` from its centre.
fn cage(a: i32, c: i32, h: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    if (6.0..7.0).contains(&r) {
        if a < 0 && c.abs() <= 1 && h <= 5 {
            return None;
        }
        let post = a == 0 || c == 0 || a.abs() == c.abs();
        return match h {
            1..=5 if post => Some(Cell::Concrete(RED)),
            1..=5 => Some(Cell::Fence),
            6 => Some(Cell::Concrete(RED)),
            _ => None,
        };
    }
    if r < 6.5 && (a == 0 || c == 0) {
        let span = (a.abs() + c.abs()) as f32 / 6.5;
        let arch = 6 + (4.0 * (1.0 - span * span).max(0.0).sqrt()).round() as i32;
        if h == arch {
            return Some(Cell::Concrete(RED));
        }
    }
    None
}

/// Trapline: a corridor between walls, its traps shown: plates, rams in the walls, a pit of
/// crystals, lamps on the walls and a striped lintel at its entrance.
fn trapline(along: i32, across: i32, h: i32) -> Option<Cell> {
    if !(1..=13).contains(&along) || across.abs() > 2 {
        return None;
    }
    if across.abs() == 2 {
        return match h {
            2 if along % 4 == 1 => Some(Cell::Ram),
            1..=4 => Some(if h == 4 {
                Cell::Concrete(CYAN)
            } else {
                Cell::Limestone
            }),
            5 if along % 3 == 1 => Some(Cell::Lamp),
            _ => None,
        };
    }
    match h {
        1 if [3, 10, 12].contains(&along) && across == 0 => Some(Cell::PressurePlate),
        0 if (6..=7).contains(&along) => None,
        5 if along == 1 => Some(Cell::Concrete(if across == 0 { BLACK } else { YELLOW })),
        _ => None,
    }
}

/// The Descent: over its shaft, four obelisks of purple glass with glowing tips, `(a, c)` from
/// its centre.
fn descent(a: i32, c: i32, h: i32) -> Option<Cell> {
    let obelisk = a.abs() == 4 && c.abs() == 4;
    match h {
        1..=5 if obelisk => Some(Cell::StainedGlass(PURPLE)),
        6 if obelisk => Some(Cell::Glowcrystal),
        1 if (3.0..=4.5).contains(&((a * a + c * c) as f32).sqrt()) && !(a < 0 && c.abs() <= 1) => {
            ((a + c).rem_euclid(3) == 0).then_some(Cell::ColouredLantern(PURPLE))
        }
        _ => None,
    }
}

/// The islets of Bed Wars, floating over the back of its islet: by their centre along and
/// across, the colour of their team and their generator.
const BED_ISLETS: [(i32, i32, u8, Cell); 4] = [
    (8, 0, WHITE, Cell::DiamondBlock),
    (8, -8, RED, Cell::IronBlock),
    (8, 8, BLUE, Cell::IronBlock),
    (13, 0, YELLOW, Cell::Gold),
];
/// The height of their tops over the islet.
const BED_H: i32 = 5;

/// Bed Wars: small islets floating over the islet, each with its bed and its generator,
/// bridged to the one in the middle with its diamonds.
fn bedwars(along: i32, across: i32, h: i32) -> Option<Cell> {
    for (k, &(ca, cc, colour, generator)) in BED_ISLETS.iter().enumerate() {
        let (a, c) = (along - ca, across - cc);
        let r = ((a * a + c * c) as f32).sqrt();
        let radius = if k == 0 { 2.6 } else { 2.2 };
        if r > radius {
            continue;
        }
        let under = BED_H - h;
        return match under {
            0 => Some(if r > radius - 1.0 && colour != WHITE {
                Cell::Wool(colour)
            } else {
                Cell::Grass
            }),
            1 if r <= radius - 0.8 => Some(Cell::Dirt),
            2 if r <= radius - 1.6 => Some(Cell::Limestone),
            -1 if k == 0 && (a, c) == (0, 0) => Some(generator),
            -2 if k == 0 && (a, c) == (0, 0) => Some(Cell::Glowcrystal),
            // a bed of two along the bridge, and the generator beside it
            -1 if k > 0 && c == 0 && (a == 0 || a == 1) && cc != 0 => Some(Cell::Bedroll(colour)),
            -1 if k > 0 && a == 0 && (c == 0 || c == 1) && cc == 0 => Some(Cell::Bedroll(colour)),
            -1 if k > 0 && (a, c) == (-1, -1) => Some(generator),
            _ => None,
        };
    }
    // the bridges, a line of wool from the middle to each
    if h == BED_H {
        let bridge =
            (along == 8 && across.abs() <= 6) || (across == 0 && (8..=11).contains(&along));
        if bridge {
            return Some(Cell::Wool(WHITE));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    /// Whether a body may not be in the cell: anything with a collision.
    fn blocks_body(cell: Cell) -> bool {
        !matches!(
            cell,
            Cell::Keep | Cell::Flower(_) | Cell::CrystalCluster | Cell::Water | Cell::PressurePlate
        )
    }

    /// Whether a player may stand on the cell: a full block.
    fn supports(cell: Cell) -> bool {
        blocks_body(cell)
            && !matches!(
                cell,
                Cell::Fence
                    | Cell::Lantern
                    | Cell::HangingLantern
                    | Cell::ColouredLantern(_)
                    | Cell::Bedroll(_)
            )
    }

    /// Whether a player may stand with its feet in the cell `(x, y, z)`: ground under it, and
    /// room for its body.
    fn standable(x: i32, y: i32, z: i32) -> bool {
        supports(cell(x, y - 1, z))
            && !blocks_body(cell(x, y, z))
            && !blocks_body(cell(x, y + 1, z))
    }

    fn feet_cell(feet: [f32; 3]) -> (i32, i32, i32) {
        cell_of(feet)
    }

    #[test]
    fn the_spawn_stands_on_the_gold_block_south_of_the_crystal() {
        let (x, y, z) = feet_cell(SPAWN);
        assert_eq!(cell(x, y - 1, z), Cell::Gold);
        assert!(standable(x, y, z));
        assert!(!fallen(SPAWN));
        assert_eq!(portal_at(SPAWN), None);
        assert_eq!(pad_at(SPAWN), None);
        // near the origin, where a joining client loads
        assert!(x.abs() < 16 && z.abs() < 16);
        // nothing stands round it to bump into on arrival
        for (dx, dz) in [
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, -1),
            (0, 1),
            (1, -1),
            (1, 0),
            (1, 1),
        ] {
            assert!(standable(x + dx, y, z + dz), "({}, {})", x + dx, z + dz);
        }
        // the crystal glows at the centre, over its basin
        assert_eq!(cell(0, SURFACE_Y + 1, 0), Cell::Glowcrystal);
        assert_eq!(cell(0, SURFACE_Y, 0), Cell::Glowcrystal);
    }

    #[test]
    fn the_crystal_grows_with_the_rounds_within_its_basin() {
        assert_eq!(
            [0, 1, 9, 10, 29, 30, 79, 80, 1000].map(crystal_stage),
            [0, 1, 1, 2, 2, 3, 3, 4, 4]
        );
        let mut sizes = Vec::new();
        for stage in 0..CRYSTAL_STAGES.len() {
            let laid = crystal_cells(stage);
            let mut size = 0;
            for x in -6..6 {
                for z in -6..6 {
                    for y in SURFACE_Y - 1..SURFACE_Y + 30 {
                        let Some(found) = crystal(stage, x, y, z) else {
                            continue;
                        };
                        assert!(laid.contains(&([x, y, z], found)), "stage {stage}");
                        assert!(in_basin(x, z), "({x}, {z})");
                        size += 1;
                    }
                }
            }
            sizes.push(size);
        }
        // a stage's cells clear the others' and leave the rim
        for ([x, y, z], _) in crystal_cells(0) {
            assert!(matches!(
                cell(x, y, z),
                Cell::Keep | Cell::Glowcrystal | Cell::StainedGlass(_)
            ));
        }
        assert!(sizes.windows(2).all(|pair| pair[0] < pair[1]), "{sizes:?}");
        assert!(crystal_label_at(4)[1] > (SURFACE_Y + 23) as f32);
    }

    #[test]
    fn each_portal_is_the_open_frame_of_its_islet() {
        for islet in ISLETS {
            let [x, y, z] = islet.sill();
            assert!(supports(cell(x, y, z)), "{}", islet.game);
            for height in 1..=OPENING_HEIGHT {
                for across in -OPENING_HALF..=OPENING_HALF {
                    let (ox, oz) = islet.world(FRAME_ALONG, across);
                    assert_eq!(cell(ox, y + height, oz), Cell::Keep, "{}", islet.game);
                }
            }
            // walking in through the opening, from the plaza
            let feet = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
            let (bx, bz) = islet.world(FRAME_ALONG - 1, 0);
            assert!(standable(bx, y + 1, bz), "{}", islet.game);
            assert_eq!(portal_at(feet), Some(&islet));
            assert_eq!(portal(islet.game), Some(&islet));
            assert_eq!(
                cell(x, y + 8, z),
                Cell::Concrete(islet.colour),
                "{}",
                islet.game
            );
            assert_eq!(islet_near(feet), Some(&islet));
            // the film fills the opening
            let (min, max) = islet.film_box();
            assert!(min[0] <= x as f32 + 0.5 && x as f32 + 0.5 <= max[0]);
            assert!(min[2] <= z as f32 + 0.5 && z as f32 + 0.5 <= max[2]);
            assert_eq!(min[1], (y + 1) as f32);
            assert_eq!(max[1], (y + 1 + OPENING_HEIGHT) as f32);
            let thin = (max[0] - min[0]).min(max[2] - min[2]);
            assert!(thin < 0.5, "{}", islet.game);
            // its title floats high over it, near enough the spawn to be read
            let [tx, ty, tz] = islet.title_at();
            assert!(ty > (islet.top() + 20) as f32);
            let far = ((tx - SPAWN[0]).powi(2) + (tz - SPAWN[2]).powi(2)).sqrt();
            assert!(far < 120.0, "{}: {far}", islet.game);
        }
        let games: Vec<&str> = ISLETS.iter().map(|i| i.game).collect();
        assert_eq!(
            games,
            [
                "replica", "floor", "course", "wall", "pass", "arena", "trapline", "descent",
                "bedwars"
            ]
        );
        let mut sorted = HALL_GAMES.to_vec();
        sorted.sort();
        let mut by_islet = games.clone();
        by_islet.sort();
        assert_eq!(sorted, by_islet, "every mode has its plinth in the Hall");
        assert_eq!(portal("course").map(|islet| islet.name), Some("The Maze"));
        assert_eq!(portal("pass").map(|islet| islet.host), Some("mason"));
        assert_eq!(portal("bedwars").map(|islet| islet.host), Some("smith"));
        assert_eq!(portal("nope"), None);
        for gone in ["front", "firebrand", "rail", "hearths"] {
            assert_eq!(portal(gone), None);
        }
    }

    #[test]
    fn the_zones_are_apart_and_none_holds_the_heart() {
        for x in -REACH..=REACH {
            for z in -REACH..=REACH {
                for y in SURFACE_Y - 2..=SURFACE_Y + 16 {
                    let held = ISLETS.iter().filter(|i| i.zone_holds(x, y, z)).count();
                    assert!(held <= 1);
                    if x * x + z * z < 50 * 50 {
                        assert_eq!(held, 0);
                    }
                }
            }
        }
    }

    /// The cells a player standing at the spawn reaches over the islands, walking a step up at
    /// a time or down any drop of two at most, without jumping over a gap, and launched by the
    /// pads: each pad's cell leads to its landing.
    fn reachable_from_spawn() -> HashSet<(i32, i32, i32)> {
        let start = feet_cell(SPAWN);
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((x, y, z)) = queue.pop_front() {
            if let Some(pad) = pad_of(x, y - 1, z) {
                let [lx, ly, lz] = pad.landing;
                if seen.insert((lx, ly + 1, lz)) {
                    queue.push_back((lx, ly + 1, lz));
                }
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, nz) = (x + dx, z + dz);
                if nx.abs() > REACH || nz.abs() > REACH {
                    continue;
                }
                for ny in [y, y + 1, y - 1, y - 2] {
                    if standable(nx, ny, nz)
                        && (ny <= y || !blocks_body(cell(x, y + 2, z)))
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

    fn reached() -> &'static HashSet<(i32, i32, i32)> {
        static REACHED: OnceLock<HashSet<(i32, i32, i32)>> = OnceLock::new();
        REACHED.get_or_init(reachable_from_spawn)
    }

    #[test]
    fn every_portal_host_and_pad_is_reached_from_the_spawn() {
        let reached = reached();
        for islet in ISLETS {
            let [x, y, z] = islet.sill();
            assert!(
                reached.contains(&(x, y + 1, z)),
                "the portal of {}",
                islet.game
            );
            let [hx, hy, hz] = islet.host_feet().map(|at| at.floor() as i32);
            assert!(
                reached.contains(&(hx, hy, hz)),
                "the host of {}",
                islet.game
            );
            // the host stands on gold, two lanterns beside it
            assert_eq!(cell(hx, hy - 1, hz), Cell::Gold, "{}", islet.game);
        }
        for pad in pads() {
            let [px, py, pz] = pad.at;
            assert!(
                reached.contains(&(px, py + 1, pz)),
                "the pad {:?} -> {:?}",
                pad.on,
                pad.to
            );
            assert_eq!(cell(px, py, pz), Cell::Gold);
            let feet = [px as f32 + 0.5, (py + 1) as f32, pz as f32 + 0.5];
            assert_eq!(pad_at(feet), Some(pad));
            // a landing is no pad, and stood on
            let [lx, ly, lz] = pad.landing;
            assert!(
                standable(lx, ly + 1, lz),
                "the landing of {:?} -> {:?}",
                pad.on,
                pad.to
            );
            let landed = [lx as f32 + 0.5, (ly + 1) as f32, lz as f32 + 0.5];
            assert_eq!(pad_at(landed), None, "{:?} -> {:?}", pad.on, pad.to);
            assert_eq!(portal_at(landed), None, "{:?} -> {:?}", pad.on, pad.to);
        }
        for [hx, hy, hz] in [NIGHT_HOST, WORKSHOP_HOST, HALL_HOST, BOARD_HOST] {
            let at = (hx.floor() as i32, hy as i32, hz.floor() as i32);
            assert!(reached.contains(&at), "{at:?}");
        }
        assert_eq!(place_near(WORKSHOP_HOST), Some(Place::Workshop));
        assert_eq!(place_near(HALL_HOST), Some(Place::HallOfRecords));
        assert_eq!(place_near(BOARD_HOST), Some(Place::Board));
        assert_eq!(place_near(NIGHT_HOST), Some(Place::Night));
    }

    #[test]
    fn the_pads_link_the_heart_and_each_islet_and_each_islet_and_its_neighbours_both_ways() {
        let pads = pads();
        assert_eq!(pads.len(), 4 * ISLETS.len());
        let linked = |on: Isle, to: Isle| pads.iter().filter(|p| p.on == on && p.to == to).count();
        for slot in 0..ISLETS.len() {
            let here = Isle::Islet(slot);
            let next = Isle::Islet((slot + 1) % ISLETS.len());
            for (a, b) in [(Isle::Heart, here), (here, next)] {
                assert_eq!(linked(a, b), 1, "{a:?} -> {b:?}");
                assert_eq!(linked(b, a), 1, "{b:?} -> {a:?}");
            }
        }
        // the pads are apart, none in another's 3 by 3
        for (i, a) in pads.iter().enumerate() {
            for b in &pads[i + 1..] {
                let apart = (a.at[0] - b.at[0]).abs().max((a.at[2] - b.at[2]).abs());
                assert!(apart >= 4, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn every_pad_flight_flies_clear_of_every_block_to_its_landing() {
        for pad in pads() {
            let [px, py, pz] = pad.at;
            let from = [px as f32 + 0.5, (py + 1) as f32, pz as f32 + 0.5];
            let velocity = pad.launch();
            let speed = velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
            assert!(speed < 50.0, "{:?} -> {:?}: {speed}", pad.on, pad.to);
            let [lx, ly, lz] = pad.landing;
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
                if at[1] > (py + 2) as f32 && at[1] > (ly + 2) as f32 - 0.5 {
                    for (ox, oz) in [(-0.3, -0.3), (0.3, -0.3), (-0.3, 0.3), (0.3, 0.3)] {
                        for oy in [0.0, 0.9, 1.8] {
                            let c = cell(
                                (at[0] + ox).floor() as i32,
                                (at[1] + oy).floor() as i32,
                                (at[2] + oz).floor() as i32,
                            );
                            assert!(
                                !blocks_body(c),
                                "{:?} -> {:?}: {c:?} at {at:?}",
                                pad.on,
                                pad.to
                            );
                        }
                    }
                }
                assert!(steps < 10_000);
            }
            let landed = [at[0] - (lx as f32 + 0.5), at[2] - (lz as f32 + 0.5)];
            assert!(
                landed[0].abs() < 0.1 && landed[1].abs() < 0.1,
                "{:?} -> {:?}: {landed:?}",
                pad.on,
                pad.to
            );
        }
    }

    #[test]
    fn the_parkour_of_the_maze_is_a_run_of_jumps_from_its_islet() {
        let islet = portal("course").unwrap();
        let steps = maze_steps();
        let reached = reached();
        let world = |(a, c, h): (i32, i32, i32)| {
            let (x, z) = islet.world(7 + a, c);
            (x, islet.top() + h, z)
        };
        // its first step is a step up from the ground, which is reached
        let (x, y, z) = world(steps[0]);
        assert!(standable(x, y + 1, z));
        let around = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        assert!(around
            .iter()
            .any(|&(dx, dz)| reached.contains(&(x + dx, y, z + dz))));
        for pair in steps.windows(2) {
            let ((x0, y0, z0), (x1, y1, z1)) = (world(pair[0]), world(pair[1]));
            assert!(standable(x0, y0 + 1, z0), "{:?}", pair[0]);
            assert!(standable(x1, y1 + 1, z1), "{:?}", pair[1]);
            let gap = (x1 - x0).abs().max((z1 - z0).abs());
            assert!((2..=3).contains(&gap), "{pair:?}: {gap}");
            assert!(y1 - y0 <= 1 && y0 >= y1 - 1, "{pair:?}");
        }
    }

    #[test]
    fn the_stair_of_the_descent_goes_down_its_shaft_and_back() {
        let islet = portal("descent").unwrap();
        let (x, z) = islet.world(7, 0);
        let bottom = islet.top() - SHAFT_DEPTH;
        assert_eq!(cell(x, bottom - 1, z), Cell::Glowcrystal);
        // the floor of the shaft is reached from the portal, and its stair climbs back
        let reached = reached();
        let floor = (-2..=2)
            .flat_map(|dx| (-2..=2).map(move |dz| (x + dx, bottom, z + dz)))
            .any(|at| reached.contains(&at));
        assert!(floor, "the bottom of the shaft");
    }

    #[test]
    fn la_voie_du_vertige_is_a_run_of_jumps_from_the_heart_and_back_with_twelve_embers() {
        let ledges = voie();
        assert!(ledges.len() > 30, "{}", ledges.len());
        assert_eq!(embers().len(), EMBERS);
        let reached = reached();
        // its first ledge is a drop from the Heart's edge, its last a step up to it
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
                .any(|&(dx, dz)| reached.contains(&(x + dx, ledge.y + up, z + dz)))
            })
        };
        assert!(near_top(&ledges[0], 3), "the start");
        assert!(near_top(ledges.last().unwrap(), 2), "the end");
        for (index, ledge) in ledges.iter().enumerate() {
            for &(x, z) in &ledge.cells {
                assert_eq!(cell(x, ledge.y, z), Cell::Moss, "ledge {index}");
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
    fn the_places_of_the_heart_are_found_near_them_and_apart() {
        for place in Place::ALL {
            let ((x, z), _) = place.centre();
            let feet = [x as f32 + 0.5, (SURFACE_Y + 1) as f32, z as f32 + 0.5];
            assert_eq!(place_near(feet), Some(place), "{place:?}");
            let [lx, ly, lz] = place.label_at();
            assert!(!blocks_body(cell(
                lx.floor() as i32,
                ly.floor() as i32,
                lz.floor() as i32
            )));
        }
        assert_eq!(place_near(SPAWN), None);
        // the Hall of Records has a plinth under each statue, nothing over it
        let plinths = hall_plinths();
        assert_eq!(plinths.len(), HALL_GAMES.len() + 1);
        for (feet, _, slot) in plinths {
            let (x, y, z) = feet_cell(feet);
            let plinth = match slot {
                HallSlot::Record(_) => Cell::ChiseledLimestone,
                HallSlot::Crown => Cell::Gold,
            };
            assert_eq!(cell(x, y - 1, z), plinth, "{slot:?}");
            assert_eq!((cell(x, y, z), cell(x, y + 1, z)), (Cell::Keep, Cell::Keep));
        }
    }

    #[test]
    fn two_waterfalls_pour_off_the_heart_into_the_clouds() {
        for (degrees, _) in PONDS {
            let angle = degrees.to_radians();
            let edge = heart_edge(angle);
            let r = edge + 0.8;
            let (x, z) = (
                (r * angle.cos()).floor() as i32,
                (r * angle.sin()).floor() as i32,
            );
            for y in VEIL_TOP + 1..=SURFACE_Y {
                assert_eq!(cell(x, y, z), Cell::Water, "({x}, {y}, {z})");
            }
            assert_eq!(cell(x, VEIL_TOP, z), Cell::Keep);
        }
    }

    #[test]
    fn every_cell_is_a_block_of_the_content() {
        let mut names = HashSet::new();
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0..=x1 {
            for z in z0..=z1 {
                let column = Column::at(x, z);
                for y in y0..=y1 {
                    names.extend(column.cell(y).name());
                }
            }
        }
        for stage in 0..CRYSTAL_STAGES.len() {
            for (_, cell) in crystal_cells(stage) {
                names.extend(cell.name());
            }
        }
        let content = std::fs::read_dir("../../../../content/rustcraft")
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect::<String>();
        let dyes =
            std::fs::read_to_string("../../../../content/rustcraft/palette_dyes.ron").unwrap();
        for name in &names {
            let known = content.contains(&format!("\"{name}\": ("))
                || content.contains(&format!("\"{name}\"]"))
                || COLOURS.iter().any(|colour| {
                    name.strip_prefix(colour).is_some_and(|rest| {
                        dyes.contains(&format!("\"{{c}}{rest}\": ("))
                            || content.contains(&format!("\"{{c}}{rest}\": ("))
                    })
                })
                || ["polished_", "chiseled_"].iter().any(|form| {
                    name.strip_prefix(form).is_some_and(|rock| {
                        content.contains(&format!("\"{rock}\""))
                            && content.contains(&format!("\"{form}{{r}}\""))
                    })
                })
                || ["_log", "_planks", "_leaves"].iter().any(|suffix| {
                    name.strip_suffix(suffix).is_some_and(|wood| {
                        content.contains(&format!("\"{{w}}{suffix}\""))
                            && content.contains(&format!("\"{wood}\""))
                    })
                });
            assert!(known, "{name} is no block of the content");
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
