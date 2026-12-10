//! The map of Le Brasier, the hub of the official network, shared by the lobby's two mods: a green
//! island floating in the morning light over a sea of clouds, the Heart, and around it a ring of
//! ten high islands (`ISLETS`), one per mode, each a district of its mode, an outer ring of eight
//! more in the gaps between them farther out (`OUTER_RING`), the two gaps behind the spawn left
//! open, and floating motes of land between and beyond them (`MOTES`). At the centre of the Heart grows the Heartcrystal,
//! taller with the rounds of the week (`crystal_stage`), under its monument (`monument`): a crown
//! of obelisks, three halos of light floating one over the other, and over them the Star of the
//! Heart, a great gem of glass and light seen from every islet. The spawn faces it from the south,
//! under the great halo. The Heart's meadows hold ten gates of the colours of the islets on the
//! paths to their pads, the host of Game Night, the board of the daily challenges with its Herald,
//! the Hall of Records, the Workshop, the Fisher's Pontoon and the Trial Forge, two waterfalls
//! pouring off its edge, three great trees, and along its west cliffs La Voie du Vertige, a secret
//! parkour with twelve embers to find (`embers`). Vines hang under every island.
//!
//! Each islet holds the majestic frame of its mode's portal (`frame`): pillars of stone with
//! windows of light of its colour, a crown, and a gem floating over it; its host, a waterfall
//! pouring off its back into the clouds, and what tells its mode from afar (`signature`), tall
//! enough to be read from the spawn: a half-built giant for Replica, crumbling floors floating one
//! over the other for Collapse, a parkour winding up into the air for The Maze, a great wall with
//! shaped holes, a pitch under a giant ball, a domed cage, a ramp under hoops toward a sky tower,
//! a shaft glowing under rings of light, islets with beds, a small floating island with its tree
//! and its cobblestone generator; on the outer ring (`outer`), a ringed orb over two goals, a
//! tilted glass room, a bomb with its fuse lit, a test chamber with two portals, a crowned
//! crystal over a chimney of sparks, a loop of track through gates, a cube of glass with crystal
//! shards, a glass tower over a shaft of embers. Beside The Maze's frame, a terrace of
//! its islet holds the École de l'Élan of The Skyway (`ecole`). Jump pads (`pads`) link the Heart
//! and each islet, each islet and its two neighbours, and each islet of the outer ring and the
//! islets of the inner one beside its gap (from a jetty past their edge), both ways; their flights
//! are clear of every block. `worldgen` lays the map into the chunks (`Column`), `gameplay` tests the players
//! against its zones and tells the clients where its floating titles and portal films go: both
//! read the same constants, so the zones are where the frames stand.
//!
//! The Heart's top is at `SURFACE_Y`, the height of the block a new player of a void world
//! stands on (`server::world::generation::VOID_SPAWN_HEIGHT`). The plans of the habitants who
//! live in the lobby walk its ways (`habitants`). Pure, with no dependency but the habitants'
//! crate (`rustcraft-habitants`) and `serde`: tested natively.

use std::sync::OnceLock;

mod ecole;
pub mod habitants;
mod outer;

pub use ecole::{
    ecole_door, ecole_sign_at, gear_at, in_ecole, loadout, zipline_posts, Gear, Station, BODY,
    ECOLE_SLOT,
};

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
/// The distance of the islets of the inner ring from the centre, of those of the outer ring, and
/// the radius of an islet before its waves.
pub const RING: f32 = 88.0;
pub const OUTER_RING: f32 = 140.0;
const ISLET: f32 = 18.0;
/// How far along its way from the islet's centre the frame of its portal stands: at its centre,
/// facing the Heart.
const FRAME_ALONG: i32 = 0;
/// The half width and the height of the opening of a frame.
const OPENING_HALF: i32 = 3;
const OPENING_HEIGHT: i32 = 9;
/// The half width of a frame, its beacons left out.
const FRAME_HALF: i32 = 6;
/// How far behind its frame, along its way, the signature of an islet stands.
const SIG: i32 = 9;
/// How far across from its way the waterfall of an islet pours off its back.
const FALL_ACROSS: i32 = -9;
/// How far from the centre of their island the pads stand, and the landings of the flights to
/// it, toward the island they link.
const HEART_PAD: f32 = 27.0;
const HEART_LANDING: f32 = 20.0;
const ISLET_PAD: f32 = 12.0;
const ISLET_LANDING: f32 = 6.0;
const NEIGHBOUR_LANDING: f32 = 8.5;
/// How far from the centre of an islet of the inner ring its jetty to an islet of the outer ring
/// reaches: the pad to it at its tip, past the islet's edge, and the landing of the flights back
/// at its root; and the half width of the jetty.
const JETTY_PAD: f32 = ISLET + 2.5;
const JETTY_LANDING: f32 = ISLET - 1.0;
const JETTY_HALF: f32 = 2.8;
/// How far round its islet's centre, in degrees, a jetty keeps from the way of its waterfall.
const JETTY_CLEAR_OF_FALL: f32 = 26.0;
/// The height of the room over a jetty, and how far from it a tree of its islet must stand.
const JETTY_ROOM: i32 = 4;
const JETTY_TREE_ROOM: f32 = 3.5;
/// How far from the centre of an islet of the outer ring the landings of the flights to it
/// stand.
const OUTER_LANDING: f32 = 9.0;
/// The box of the whole map, from the centre on x and z, and its top.
const REACH: i32 = 168;
const TOP: i32 = SURFACE_Y + 64;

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
const MAGENTA: u8 = 2;
const LIGHT_BLUE: u8 = 3;
const YELLOW: u8 = 4;
const LIME: u8 = 5;
const PINK: u8 = 6;
const GRAY: u8 = 7;
const LIGHT_GRAY: u8 = 8;
const CYAN: u8 = 9;
const PURPLE: u8 = 10;
const BLUE: u8 = 11;
const BROWN: u8 = 12;
const GREEN: u8 = 13;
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

/// An islet of a ring: a district of its mode.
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
    /// Where it stands: `None` on the inner ring, at its slot; on the outer ring, in the gap
    /// between the slots `gap` and `gap + 1` of the inner ring, beyond them.
    pub gap: Option<usize>,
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
        gap: None,
    }
}

/// An islet of the outer ring, in the gap after the slot `gap` of the inner ring.
#[allow(clippy::too_many_arguments)]
const fn outer(
    game: &'static str,
    name: &'static str,
    colour: u8,
    rgb: u32,
    film: Film,
    host: &'static str,
    rise: i32,
    gap: usize,
) -> Islet {
    Islet {
        gap: Some(gap),
        ..islet(game, name, colour, rgb, film, host, rise)
    }
}

/// The islets of the inner ring: the first `INNER` of `ISLETS`, one per slot.
pub const INNER: usize = 10;

/// The islets: first those of the inner ring, by their slot, the first north, behind the
/// crystal as the spawn sees it, then every `SLOT_DEGREES` towards the west, the south and the
/// east; then those of the outer ring, higher and farther, each in a gap of the inner ring,
/// reached from the two islets on its sides. The two gaps south of the Heart, behind the spawn,
/// stay open. No two islets linked by a pad share a colour (`pads`), nor the Heart's white.
pub const ISLETS: [Islet; 18] = [
    islet(
        "replica",
        "Replica",
        YELLOW,
        0xFFD84A,
        Film::Gold,
        "mason",
        14,
    ),
    islet(
        "floor",
        "Collapse",
        LIGHT_BLUE,
        0x6FD3FF,
        Film::Frost,
        "farmer",
        9,
    ),
    islet(
        "course",
        "The Maze",
        LIME,
        0x9BE23A,
        Film::Verdant,
        "cartographer",
        16,
    ),
    islet(
        "wall",
        "The Wall",
        ORANGE,
        0xFF8A2A,
        Film::Ember,
        "shepherd",
        11,
    ),
    islet("pass", "The Pass", PINK, 0xFF8FC0, Film::Prism, "mason", 6),
    islet(
        "arena",
        "The Cage",
        RED,
        0xFF4A3D,
        Film::Storm,
        "healer",
        12,
    ),
    islet(
        "skyway",
        "The Skyway",
        MAGENTA,
        0xF26BDC,
        Film::Ember,
        "librarian",
        7,
    ),
    islet(
        "descent",
        "The Descent",
        PURPLE,
        0xB678FF,
        Film::Abyss,
        "cartographer",
        15,
    ),
    islet(
        "bedwars",
        "Bed Wars",
        BLUE,
        0x5A8CFF,
        Film::Aurora,
        "smith",
        11,
    ),
    islet(
        "skyblock",
        "Skyblock",
        CYAN,
        0x46E0B4,
        Film::Verdant,
        "farmer",
        10,
    ),
    outer(
        "orb",
        "The Orb",
        GREEN,
        0x7CE38B,
        Film::Aurora,
        "librarian",
        24,
        0,
    ),
    outer(
        "chambers",
        "The Chambers",
        GRAY,
        0x5AB4FF,
        Film::Prism,
        "cartographer",
        20,
        1,
    ),
    outer(
        "vertigo",
        "Vertigo",
        PURPLE,
        0xE08CFF,
        Film::Prism,
        "healer",
        26,
        2,
    ),
    outer(
        "pit",
        "The Pit",
        BROWN,
        0xFF7A2E,
        Film::Ember,
        "smith",
        22,
        3,
    ),
    outer(
        "overload",
        "Overload",
        YELLOW,
        0xFFF06A,
        Film::Storm,
        "shepherd",
        24,
        6,
    ),
    outer(
        "redline",
        "The Red Line",
        RED,
        0xFF3B3B,
        Film::Ember,
        "mason",
        20,
        7,
    ),
    outer(
        "bombercraft",
        "Bombercraft",
        BLACK,
        0xFF6A3D,
        Film::Storm,
        "smith",
        22,
        8,
    ),
    outer(
        "weightless",
        "The Room Without Up",
        LIGHT_GRAY,
        0xCFE3FF,
        Film::Frost,
        "librarian",
        26,
        9,
    ),
];

/// The angle between two islets of the inner ring, in degrees: they share it evenly.
const SLOT_DEGREES: f32 = 360.0 / INNER as f32;
/// The angle of the first slot, north of the Heart, in degrees from +x towards +z.
const FIRST_SLOT_DEGREES: f32 = 270.0;

/// The islet of `game`, if the hub has one.
pub fn portal(game: &str) -> Option<&'static Islet> {
    ISLETS.iter().find(|islet| islet.game == game)
}

/// The English name of `game`, if the lobby has a portal to it.
pub fn game_name(game: &str) -> Option<&'static str> {
    portal(game).map(|islet| islet.name)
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

/// The key of the name of `game` in the lang files (`<game>.name`), if the lobby has a portal to
/// it.
pub fn game_key(game: &str) -> Option<String> {
    game_name(game).map(|_| format!("{game}.name"))
}

/// The lines of a side panel the host shows (`SIDEBAR_LINES` of `server/src/mods/host.rs`).
const SIDEBAR_LINES: usize = 15;

/// The side panel of a player, in lines of the lang files: its shards, wins and rounds (`record`, `None` until the hub told
/// them, `Err` when it could not), its embers found, then where it is queued (`queued`: the game,
/// and whether its instance starts) or a blank line, and the games with the players `playing`
/// them now, the most played first, as many as the lines the host shows of a panel hold; the
/// last line then counts those left out.
pub fn sidebar(
    record: Option<Result<(u64, u32, u32), ()>>,
    embers: u32,
    queued: Option<(&str, bool)>,
    playing: impl Fn(&str) -> u32,
) -> Vec<String> {
    let mut lines = match record {
        None => vec![
            lang("lobby.sidebar.shards", &["..."]),
            lang("lobby.sidebar.wins_loading", &[]),
        ],
        Some(Err(())) => vec![lang("lobby.sidebar.unavailable", &[])],
        Some(Ok((coins, wins, played))) => vec![
            lang("lobby.sidebar.shards", &[&coins.to_string()]),
            lang(
                "lobby.sidebar.wins",
                &[&wins.to_string(), &played.to_string()],
            ),
        ],
    };
    lines.push(lang(
        "lobby.sidebar.embers",
        &[&embers.to_string(), &EMBERS.to_string()],
    ));
    lines.push(match queued {
        None => String::new(),
        Some((game, starting)) => {
            let name = game_key(game).unwrap_or_else(|| game.to_string());
            let key = if starting {
                "lobby.sidebar.starting"
            } else {
                "lobby.sidebar.looking"
            };
            lang(key, &[&name])
        }
    });
    lines.push(lang("lobby.sidebar.games", &[]));
    let mut games: Vec<(&str, u32)> = ISLETS
        .iter()
        .map(|islet| (islet.game, playing(islet.game)))
        .collect();
    // the most played first, the others in the order of the rings
    games.sort_by_key(|&(_, players)| std::cmp::Reverse(players));
    let room = SIDEBAR_LINES - lines.len();
    let shown = if games.len() > room { room - 1 } else { room };
    for &(game, players) in games.iter().take(shown) {
        lines.push(lang(
            "lobby.sidebar.game",
            &[game, &format!("{game}.name"), &players.to_string()],
        ));
    }
    if games.len() > shown {
        lines.push(lang(
            "lobby.sidebar.more",
            &[&(games.len() - shown).to_string()],
        ));
    }
    lines
}

/// The angle of the slot `slot` of the ring, in radians, from +x towards +z.
fn slot_angle(slot: usize) -> f32 {
    (FIRST_SLOT_DEGREES - SLOT_DEGREES * slot as f32).to_radians()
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

/// The angle of the gap after the slot `gap` of the inner ring, in radians: halfway to the next.
fn gap_angle(gap: usize) -> f32 {
    slot_angle(gap) - (SLOT_DEGREES / 2.0).to_radians()
}

/// The slots of the islets of the inner ring an islet of the outer ring is linked to: the two
/// on the sides of its gap, but The Maze's on the side of its École, whose terrace and zipline
/// would stand in the flights.
fn sides(outer: &Islet) -> impl Iterator<Item = usize> {
    let (x, z) = outer.centre();
    let ecole_side = ISLETS[ECOLE_SLOT].local(x, z).1 > 0;
    outer
        .gap
        .into_iter()
        .flat_map(|gap| [gap, (gap + 1) % INNER])
        .filter(move |&side| !(side == ECOLE_SLOT && ecole_side))
}

impl Islet {
    /// Its index in `ISLETS`: on the inner ring, its slot.
    pub fn slot(&self) -> usize {
        ISLETS.iter().position(|islet| islet == self).unwrap_or(0)
    }

    /// Whether it stands on the outer ring.
    pub fn is_outer(&self) -> bool {
        self.gap.is_some()
    }

    /// The angle of its centre from the Heart's, in radians.
    fn angle(&self) -> f32 {
        match self.gap {
            None => slot_angle(self.slot()),
            Some(gap) => gap_angle(gap),
        }
    }

    /// The height of its top.
    pub fn top(&self) -> i32 {
        SURFACE_Y + self.rise
    }

    /// The cell at the centre of the islet.
    pub fn centre(&self) -> (i32, i32) {
        let angle = self.angle();
        let ring = if self.is_outer() { OUTER_RING } else { RING };
        (
            (ring * angle.cos()).round() as i32,
            (ring * angle.sin()).round() as i32,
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
    pub(crate) fn point(&self, along: f32, across: f32, h: f32) -> [f32; 3] {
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
        self.frame_film_box(0)
    }

    /// The box of the opening of a frame on it whose middle is `across` its centre.
    pub(crate) fn frame_film_box(&self, across: i32) -> ([f32; 3], [f32; 3]) {
        let (along, across) = (FRAME_ALONG as f32, across as f32);
        let half = OPENING_HALF as f32 + 0.5;
        let a = self.point(along - 0.1, across - half, 0.0);
        let b = self.point(along + 0.1, across + half, OPENING_HEIGHT as f32);
        (
            [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        )
    }

    /// Where its floating title goes: high over its signature, seen from the spawn.
    pub fn title_at(&self) -> [f32; 3] {
        self.point(SIG as f32, 0.0, 36.0)
    }

    /// Whether the cell `(x, y, z)` is in the zone of this islet's portal: the opening of its
    /// frame and the cells just past it, from the floor up.
    pub fn zone_holds(&self, x: i32, y: i32, z: i32) -> bool {
        self.frame_zone_holds(0, x, y, z)
    }

    /// Whether the cell `(x, y, z)` is in the zone of a frame on it whose middle is `middle`
    /// across its centre.
    pub(crate) fn frame_zone_holds(&self, middle: i32, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (FRAME_ALONG..=FRAME_ALONG + 1).contains(&along)
            && (across - middle).abs() <= OPENING_HALF
            && (self.top() + 1..=self.top() + OPENING_HEIGHT).contains(&y)
    }

    /// Whether the cell `(x, y, z)` is near enough the frame for the name of its mode to be
    /// shown.
    pub fn near(&self, x: i32, y: i32, z: i32) -> bool {
        self.frame_near(0, x, y, z)
    }

    /// Whether the cell `(x, y, z)` is near a frame on it whose middle is `middle` across its
    /// centre.
    pub(crate) fn frame_near(&self, middle: i32, x: i32, y: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        (FRAME_ALONG - 9..=FRAME_ALONG + 2).contains(&along)
            && (across - middle).abs() <= 7
            && (self.top() - 2..=self.top() + 12).contains(&y)
    }

    /// The cell of its host's stand, on its top, `(along, across)`: the first of a few spots
    /// beside the plaza or the frame that is clear of its pads and its landings.
    fn host_cell(&self) -> (i32, i32) {
        const SPOTS: [(i32, i32); 10] = [
            (-8, 8),
            (-8, -8),
            (-10, 6),
            (-10, -6),
            (-12, 5),
            (-12, -5),
            (-3, 10),
            (-3, -10),
            (-8, 11),
            (-8, -11),
        ];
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

    /// The jetties of an islet of the inner ring, one toward each islet of the outer ring in a
    /// gap on its sides: the angle of each in its frame, in radians from its way toward its
    /// right. A jetty points at its islet of the outer ring, but keeps clear of the waterfall.
    fn jetty_angles(&self) -> impl Iterator<Item = f32> + '_ {
        let fall =
            (FALL_ACROSS as f32).atan2((ISLET * ISLET - (FALL_ACROSS * FALL_ACROSS) as f32).sqrt());
        let clear = JETTY_CLEAR_OF_FALL.to_radians();
        self.outer_links().map(move |outer| {
            let (x, z) = outer.centre();
            let (along, across) = self.local(x, z);
            let angle = (across as f32).atan2(along as f32);
            if (angle - fall).abs() < clear {
                fall - clear
            } else {
                angle
            }
        })
    }

    /// The islets of the outer ring an islet of the inner ring is linked to (`sides`).
    fn outer_links(&self) -> impl Iterator<Item = &'static Islet> + '_ {
        let slot = self.slot();
        ISLETS
            .iter()
            .filter(move |outer| !self.is_outer() && sides(outer).any(|side| side == slot))
    }

    /// The jetty toward the islet of the outer ring `outer`: the cells of its tip and of its
    /// root, in the world, on its top.
    fn jetty_to(&self, outer: &Islet) -> ([i32; 3], [i32; 3]) {
        let angle = self
            .outer_links()
            .zip(self.jetty_angles())
            .find_map(|(islet, angle)| (islet == outer).then_some(angle))
            .unwrap_or(0.0);
        let cell = |r: f32| {
            let [x, _, z] = self.point(r * angle.cos(), r * angle.sin(), 0.0);
            [x.floor() as i32, self.top(), z.floor() as i32]
        };
        (cell(JETTY_PAD), cell(JETTY_LANDING))
    }

    /// How far within the edge of one of its jetties the cell `(along, across)` of its frame is:
    /// negative outside them.
    fn jetty_rim(&self, along: i32, across: i32) -> f32 {
        let p = [along as f32, across as f32];
        self.jetty_angles()
            .map(|angle| {
                let (cos, sin) = (angle.cos(), angle.sin());
                let root = [JETTY_LANDING * cos, JETTY_LANDING * sin];
                let tip = [JETTY_PAD * cos, JETTY_PAD * sin];
                JETTY_HALF - segment_distance(p, root, tip)
            })
            .fold(f32::NEG_INFINITY, f32::max)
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

    /// The key of its name in `assets/lang/*.ron`.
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
    // between the rings, from the tip of the inner islet's jetty and back to its root
    match (on.islet(), to.islet()) {
        (Some(inner), Some(outer)) if outer.is_outer() => {
            return Pad {
                on,
                to,
                at: inner.jetty_to(outer).0,
                landing: toward(to, on, OUTER_LANDING),
            };
        }
        (Some(outer), Some(inner)) if outer.is_outer() => {
            return Pad {
                on,
                to,
                at: toward(on, to, ISLET_PAD),
                landing: inner.jetty_to(outer).1,
            };
        }
        _ => {}
    }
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

/// Every jump pad: one on the Heart to each islet of the inner ring and one back on each, one
/// on each of them to each of its two neighbours, and one each way between each islet of the
/// outer ring and those of the inner ring on the sides of its gap (`sides`).
pub fn pads() -> &'static [Pad] {
    static PADS: OnceLock<Vec<Pad>> = OnceLock::new();
    PADS.get_or_init(|| {
        let mut pads = Vec::new();
        for slot in 0..INNER {
            let here = Isle::Islet(slot);
            let next = Isle::Islet((slot + 1) % INNER);
            let previous = Isle::Islet((slot + INNER - 1) % INNER);
            pads.push(pad(Isle::Heart, here));
            pads.push(pad(here, Isle::Heart));
            pads.push(pad(here, next));
            pads.push(pad(here, previous));
        }
        for (slot, islet) in ISLETS.iter().enumerate() {
            let here = Isle::Islet(slot);
            for side in sides(islet) {
                pads.push(pad(here, Isle::Islet(side)));
                pads.push(pad(Isle::Islet(side), here));
            }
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

    /// Where the label over it goes, saying where it sends: low, at the chest of a player
    /// coming to it, under the eyes of one standing on it.
    pub fn label_at(&self) -> [f32; 3] {
        let [x, y, z] = Pad::feet(self.at);
        [x, y + 1.2, z]
    }

    /// The box of the thin film of light over it, which shows it from afar.
    pub fn film_box(&self) -> ([f32; 3], [f32; 3]) {
        let [x, y, z] = Pad::feet(self.at);
        ([x - 1.5, y + 0.02, z - 1.5], [x + 1.5, y + 0.12, z + 1.5])
    }

    /// The feet of a player launched by it: at the centre of the pad, whence its flight
    /// starts.
    pub fn start_feet(&self) -> [f32; 3] {
        Pad::feet(self.at)
    }

    /// The feet of a player at its landing: where its flight ends, and where a player who fell
    /// during or just after it is put back.
    pub fn landing_feet(&self) -> [f32; 3] {
        Pad::feet(self.landing)
    }

    /// The seconds its flight lasts.
    pub fn flight_seconds(&self) -> f32 {
        self.flight().duration
    }

    /// What to do for a player in its flight, its feet at `feet`, `elapsed` seconds after its
    /// launch from the centre of the pad (`start_feet`) at `launch`. Its way across is the
    /// straight line from the pad to the landing: how far along it the feet are, not the time,
    /// says where on the flight they should be, so that the lag of a player's inputs, which
    /// the server moves it by, does not count as straying. Feet off that point by more than
    /// `FLIGHT_STRAY` across, `FLIGHT_SINK` under or `FLIGHT_LIFT` over are put back on it, at
    /// the velocity of the flight there: the keys, which push a player in the air, a sprint or
    /// a jump never send it elsewhere than the landing. Feet that came down at the landing's
    /// height have landed, there or else put there; and so are those that fly `FLIGHT_OVERDUE`
    /// past its duration.
    pub fn steer(&self, feet: [f32; 3], elapsed: f32) -> Steer {
        let flight = self.flight();
        let landing = self.landing_feet();
        let land = Steer::Land { feet: landing };
        if elapsed > flight.duration + FLIGHT_OVERDUE {
            return land;
        }
        let across =
            |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let progress = flight.progress(feet);
        let descending = progress > 0.5;
        // down at the landing's height, or past it: the flight is over
        if (descending && feet[1] <= landing[1] + 0.25) || progress > 1.0 + 0.1 {
            return if across(feet, landing) <= LANDING_REACH && (feet[1] - landing[1]).abs() < 1.0 {
                Steer::Landed
            } else {
                land
            };
        }
        let t = progress.clamp(0.0, 1.0) * flight.duration;
        let on_way = flight.feet_at(t);
        let rise = feet[1] - on_way[1];
        if across(feet, on_way) > FLIGHT_STRAY || rise < -FLIGHT_SINK || rise > FLIGHT_LIFT {
            Steer::Correct {
                feet: on_way,
                velocity: flight.velocity_at(t),
            }
        } else {
            Steer::Fly
        }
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

/// How far, in blocks, feet in a pad's flight may stray across its way before the lobby puts
/// them back on it (`Pad::steer`): the keys push a player in the air.
const FLIGHT_STRAY: f32 = 0.6;
/// How far below, and above, the height of the flight where they are feet may be before they
/// are put back on it.
const FLIGHT_SINK: f32 = 1.0;
const FLIGHT_LIFT: f32 = 1.5;
/// How far from the landing, across, feet that came down there count as landed.
const LANDING_REACH: f32 = 1.5;
/// The seconds past its duration a flight may last, the lag of a player's inputs, before its
/// player is put on the landing.
const FLIGHT_OVERDUE: f32 = 1.5;

/// What the lobby does for a player in the flight of a pad (`Pad::steer`), each tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Steer {
    /// It flies on its way: nothing.
    Fly,
    /// It strayed: its feet go to `feet`, on its way, and it flies on at `velocity`.
    Correct { feet: [f32; 3], velocity: [f32; 3] },
    /// It came down on the landing: the flight is over.
    Landed,
    /// It came down off the landing, or too late: its feet go to the landing, the flight over.
    Land { feet: [f32; 3] },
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

    /// Its feet `t` seconds after the launch.
    fn feet_at(&self, t: f32) -> [f32; 3] {
        [
            self.from[0] + self.velocity[0] * t,
            self.feet_y(t),
            self.from[2] + self.velocity[2] * t,
        ]
    }

    /// Its velocity `t` seconds after the launch.
    fn velocity_at(&self, t: f32) -> [f32; 3] {
        [
            self.velocity[0],
            self.velocity[1] - GRAVITY * t,
            self.velocity[2],
        ]
    }

    /// How far feet at `feet` are along its way across, from 0 at the pad to 1 at the
    /// landing: their projection on the straight line between them.
    fn progress(&self, feet: [f32; 3]) -> f32 {
        let (vx, vz) = (self.velocity[0], self.velocity[2]);
        let (dx, dz) = (feet[0] - self.from[0], feet[2] - self.from[2]);
        let way = (vx * vx + vz * vz) * self.duration;
        (dx * vx + dz * vz) / way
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

    /// The key of the line shown near it, in `assets/lang/*.ron`.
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

    /// The key of the label over it, in `assets/lang/*.ron`, and its subtitle's.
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
            // just over its crystal: higher, it hid the title of Skyblock seen from the spawn
            Place::TrialForge => 9.5,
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
pub const NIGHT_HOST: [f32; 3] = [-5.5, (SURFACE_Y + 1) as f32, 19.5];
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

/// The columns of the plinths of the records, from the Hall's centre: those of the front rows
/// (`z = ±2`), and those of the back rows (`z = ±3`), between them, a block higher.
const HALL_FRONT_XS: [i32; 5] = [-4, -2, 0, 2, 4];
const HALL_BACK_XS: [i32; 4] = [-3, -1, 1, 3];
/// The column of the plinth of the crowned, on the aisle (`z = 0`).
const HALL_CROWN: i32 = -5;

/// The cells of the plinths of the records, `(x, z)` from the Hall's centre, and their height:
/// the front rows, the north one first, from the west, then the back rows.
fn hall_record_cells() -> impl Iterator<Item = (i32, i32, i32)> {
    let front = [-2, 2]
        .into_iter()
        .flat_map(|z| HALL_FRONT_XS.map(|x| (x, z, 1)));
    let back = [-3, 3]
        .into_iter()
        .flat_map(|z| HALL_BACK_XS.map(|x| (x, z, 2)));
    front.chain(back)
}

/// The plinths of the Hall: where the feet of each statue stand, the way it looks (in degrees,
/// 0 toward -z, 90 toward -x, 180 toward +z), and what it shows. The records of the inner ring's
/// games stand on the front rows of the Hall, those of the outer ring's on the back rows, over
/// the shoulders of the first; the crowned at the west end of the aisle.
pub fn hall_plinths() -> Vec<([f32; 3], f32, HallSlot)> {
    let feet = |x: i32, z: i32, height: i32| {
        [
            (HALL.0 + x) as f32 + 0.5,
            (SURFACE_Y + 1 + height) as f32,
            (HALL.1 + z) as f32 + 0.5,
        ]
    };
    let mut plinths: Vec<_> = ISLETS
        .iter()
        .zip(hall_record_cells())
        .map(|(islet, (x, z, height))| {
            // the north rows look south to the aisle, the south rows north
            let yaw = if z < 0 { 180.0 } else { 0.0 };
            (feet(x, z, height), yaw, HallSlot::Record(islet.game))
        })
        .collect();
    // the crowned looks east, down the aisle
    plinths.push((feet(HALL_CROWN, 0, 1), 270.0, HallSlot::Crown));
    plinths
}

/// The centres of the Hall of Records (west, its aisle along the way out), of the Workshop
/// (east), of the board of the challenges (east, facing the spawn) and of the Trial Forge
/// (north-east), on the Heart: each between two paths to the islets.
const HALL: (i32, i32) = (-26, 0);
const WORKSHOP: (i32, i32) = (21, 0);
const BOARD: (i32, i32) = (16, 12);
const TRIAL: (i32, i32) = (15, -11);
/// The angle of the Fisher's Pontoon, out over the north-east edge, and how far its platform is
/// from the centre.
const PONTOON_ANGLE: f32 = 288.0;
const PONTOON_END: f32 = 39.0;
/// The great trees of the Heart: the cells of the west-north corner of their trunks.
const TREES: [(i32, i32); 3] = [(-8, -22), (-20, -15), (-23, 16)];
/// The ponds whose streams pour off the edge, by their angle and their distance from the centre.
const PONDS: [(f32, f32); 2] = [(72.0, 25.0), (324.0, 26.0)];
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
const CRYSTAL_HEIGHT: [i32; 5] = [9, 12, 16, 20, 25];
const CRYSTAL_WIDTH: [f32; 5] = [2.0, 2.3, 2.7, 3.0, 3.3];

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
/// shell of ice, turning to snow towards its tip, studded with light.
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
    Some(if closed || hash(x * 7 + h, z, 5).is_multiple_of(9) {
        Cell::Glowcrystal
    } else if (h as f32) < CRYSTAL_HEIGHT[stage] as f32 * 0.7 {
        Cell::Ice
    } else {
        Cell::Snow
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
    Ice,
    Snow,
    /// A vine hanging under an island.
    CaveVine,
    /// A lantern of a colour of `COLOURS` hanging from the block over it.
    HangingColouredLantern(u8),
    ZiplinePost,
    /// The cap of a bounce mushroom, which throws who lands on it high up.
    BounceCap,
    Stone,
    Cobblestone,
    Lava,
    Chest,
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
            Cell::Ice => "ice".into(),
            Cell::Snow => "snow".into(),
            Cell::CaveVine => "cave_vine".into(),
            Cell::HangingColouredLantern(colour) => {
                format!("hanging_{}_lantern", COLOURS[usize::from(colour)])
            }
            Cell::ZiplinePost => "zipline_post".into(),
            Cell::BounceCap => "bounce_mushroom_cap".into(),
            Cell::Stone => "stone".into(),
            Cell::Cobblestone => "cobblestone".into(),
            Cell::Lava => "lava".into(),
            Cell::Chest => "chest".into(),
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
    if rim < 1.2 && hash(x, z, (y as u32).wrapping_add(7)).is_multiple_of(4) {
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
/// path to Replica, round the west, to its end south by the path to The Cage.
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
    /// How far within the edge of the terrace of The Maze's islet the column is (`ecole`).
    terrace: f32,
    /// How far within the edge of a jetty of its islet the column is (`Islet::jetty_rim`).
    jetty: f32,
    local: (i32, i32),
    area: Area,
    /// The block at the top of its island, `Keep` off the islands.
    top: Cell,
    /// The ledges of La Voie du Vertige in the column, by their height.
    ledges: Vec<(i32, bool)>,
    /// The heights the flights of the pads pass at over the column: what stands there is left
    /// out, so that they fly clear.
    flights: Vec<(f32, f32)>,
    /// The mote of land of the column, off the islands, if any: its index, how far from its
    /// centre the column is, and its edge towards it (`mote_of`).
    mote: Option<(usize, f32, f32)>,
}

impl Column {
    /// The column `(x, z)`.
    pub fn at(x: i32, z: i32) -> Self {
        let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
        let distance = (fx * fx + fz * fz).sqrt();
        let angle = fz.atan2(fx);
        let degrees = angle.to_degrees().rem_euclid(360.0);
        let slot = ((FIRST_SLOT_DEGREES - degrees) / SLOT_DEGREES)
            .round()
            .rem_euclid(INNER as f32) as usize;
        // past halfway to the outer ring, the islet of the outer ring in the gap of its angle
        let gap = ((FIRST_SLOT_DEGREES - degrees) / SLOT_DEGREES - 0.5)
            .round()
            .rem_euclid(INNER as f32) as usize;
        let slot = match ISLETS.iter().position(|islet| islet.gap == Some(gap)) {
            Some(outer) if distance > (RING + OUTER_RING) / 2.0 => outer,
            _ => slot,
        };
        // the terrace of The Maze's islet reaches past the angle of its slot
        let (along, across) = ISLETS[ECOLE_SLOT].local(x, z);
        let terrace = ecole::terrace_rim(along, across);
        let slot = if terrace >= 0.0 { ECOLE_SLOT } else { slot };
        let islet = &ISLETS[slot];
        let (cx, cz) = islet.centre();
        let (ix, iz) = (fx - cx as f32 - 0.5, fz - cz as f32 - 0.5);
        let from_islet = (ix * ix + iz * iz).sqrt();
        let islet_edge = islet_edge(slot, iz.atan2(ix));
        let local = islet.local(x, z);
        let jetty = islet.jetty_rim(local.0, local.1);
        let edge = heart_edge(angle);
        let area = if distance <= edge {
            Area::Heart
        } else if from_islet <= islet_edge || terrace >= 0.0 || jetty >= 0.0 {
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
        let mote = if area == Area::Void {
            mote_of(x, z)
        } else {
            None
        };
        let flights = if area == Area::Void && distance > edge + 8.0 && mote.is_none() {
            // nothing stands in the void but the ledges, the pontoon, the falls and the motes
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
            terrace,
            jetty,
            local,
            area,
            top: Cell::Keep,
            ledges,
            flights,
            mote,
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
            if rim < 2.0 {
                return hanging_vine(x, y, z, bottom).unwrap_or(Cell::Keep);
            }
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
            let ray_of_gold = (0..INNER).any(|slot| {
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
        for slot in 0..INNER {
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
        let paved = [(HALL, 6, 4), (WORKSHOP, 3, 3), (TRIAL, 4, 1), (BOARD, 2, 3)]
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
        if (BASIN..=BASIN_RIM).contains(&self.distance) && h <= 2 {
            let quarter = (x == 0 || z == 0) && (x.abs() == 4 || z.abs() == 4);
            return match h {
                1 => Some(Cell::ChiseledLimestone),
                2 if quarter => Some(Cell::CrystalCluster),
                _ => None,
            };
        }
        if let Some(cell) = monument(x, h, z) {
            return Some(cell);
        }
        if self.in_flight(y) {
            return None;
        }
        // the lantern posts of the plaza's ring, between the paths, but one by the spawn
        let spawn = (SPAWN[0].floor() as i32, SPAWN[2].floor() as i32);
        for post in 0..INNER {
            let angle = slot_angle(post) + (SLOT_DEGREES / 2.0).to_radians();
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
        for (slot, islet) in ISLETS.iter().enumerate().take(INNER) {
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
        // the fall of the islet, off its back
        let (along, across) = self.local;
        if self.from_islet > self.islet_edge
            && self.from_islet <= self.islet_edge + 1.5
            && islet_fall(along, across)
            && (VEIL_TOP + 1..=self.islet.top()).contains(&y)
        {
            return Cell::Water;
        }
        self.mote_cell(y).unwrap_or(Cell::Keep)
    }

    /// A mote of land floating off the islands: a disc of meadow over a cone of stone with light
    /// at its tip and vines under its rim, and its crest; a mote of a fall has a pond whose
    /// stream pours off its edge away from the Heart.
    fn mote_cell(&self, y: i32) -> Option<Cell> {
        let (index, from, edge) = self.mote?;
        let (_, _, _, radius, crest) = MOTES[index];
        let ([cx, cz], top) = mote_centre(index);
        let (fx, fz) = (self.x as f32 + 0.5 - cx, self.z as f32 + 0.5 - cz);
        // its way out from the Heart
        let length = (cx * cx + cz * cz).sqrt();
        let (ux, uz) = (cx / length, cz / length);
        let (out, across) = (fx * ux + fz * uz, -fx * uz + fz * ux);
        let stream = crest == Crest::Fall && out >= 0.0 && across.abs() <= 1.0;
        let h = y - top;
        if from > edge {
            return (stream && (VEIL_TOP + 1..=top).contains(&y)).then_some(Cell::Water);
        }
        if h > 0 {
            if self.in_flight(y) {
                return None;
            }
            let (dx, dz) = (self.x - cx.floor() as i32, self.z - cz.floor() as i32);
            let crest = match crest {
                Crest::Tree => small_tree(dx, h, dz),
                Crest::Crystal => {
                    let width = 1.7 - h as f32 * 0.17;
                    let r = (fx * fx + fz * fz).sqrt();
                    if r > width {
                        None
                    } else if r < width - 0.9 {
                        Some(Cell::Glowcrystal)
                    } else {
                        Some(Cell::StainedGlass(if h > 5 { WHITE } else { LIGHT_BLUE }))
                    }
                }
                Crest::Arch => {
                    let (o, c) = (out.abs(), across.abs());
                    match h {
                        1..=5 if o <= 0.6 && (1.5..=2.6).contains(&c) => Some(if h == 1 {
                            Cell::ChiseledLimestone
                        } else {
                            Cell::PolishedLimestone
                        }),
                        6 if o <= 0.6 && c <= 2.6 => Some(Cell::ChiseledLimestone),
                        7 if o <= 0.6 && c <= 1.2 => Some(Cell::Gold),
                        5 if o <= 0.6 && c <= 0.5 => Some(Cell::HangingLantern),
                        _ => None,
                    }
                }
                Crest::Fall => None,
            };
            if crest.is_some() {
                return crest;
            }
            let meadow = !stream && (fx * fx + fz * fz).sqrt() > 1.5;
            return (h == 1 && meadow).then(|| bloom(self.x, self.z)).flatten();
        }
        let pond = crest == Crest::Fall && (fx * fx + fz * fz).sqrt() <= 1.5;
        if h == 0 {
            return Some(if stream || pond {
                Cell::Water
            } else {
                meadow(self.x, self.z)
            });
        }
        let rim = edge - from;
        let depth = 2.0 + radius * 1.8 * (rim / edge).max(0.0).powf(0.7);
        let bottom = top - depth as i32 - (hash(self.x, self.z, 6) % 2) as i32;
        if y < bottom {
            return if rim < 1.8 {
                hanging_vine(self.x, y, self.z, bottom)
            } else {
                None
            };
        }
        if h == -1 && (stream || pond) {
            return Some(Cell::Limestone);
        }
        Some(underside(self.x, y, self.z, top, bottom, rim))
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
        if let Some(cell) = frame(islet.colour, along, across, h) {
            return cell;
        }
        if islet.slot() == ECOLE_SLOT {
            if let Some(cell) = ecole::ecole_cell(along, across, h) {
                return cell;
            }
        }
        if let Some(cell) = signature_below(islet, along, across, h) {
            return cell;
        }
        if h > 0 {
            // the room of the pad and of the landing of a jetty
            if self.in_flight(y) || (self.jetty >= 0.0 && h <= JETTY_ROOM) {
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
        if h == -1 && self.top == Cell::Water {
            return Cell::Limestone;
        }
        let rim = (self.islet_edge - self.from_islet)
            .max(self.terrace)
            .max(self.jetty);
        let depth = 4.0 + 26.0 * (rim / self.islet_edge).max(0.0).powf(0.7);
        let bottom = top - depth as i32 - (hash(self.x, self.z, 4) % 2) as i32;
        if y < bottom {
            if rim < 2.5 {
                return hanging_vine(self.x, y, self.z, bottom).unwrap_or(Cell::Keep);
            }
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
        // a jetty, paved, its border chiselled
        if self.jetty >= 0.0 {
            return if self.jetty < 0.8 {
                Cell::ChiseledLimestone
            } else {
                Cell::PolishedLimestone
            };
        }
        let (host_along, host_across) = islet.host_cell();
        if (along - host_along).abs() <= 1 && (across - host_across).abs() <= 1 {
            return if (along, across) == (host_along, host_across) {
                Cell::Gold
            } else {
                Cell::PolishedLimestone
            };
        }
        // the plaza before the frame, and its sill of gold under the opening
        if (FRAME_ALONG - 6..FRAME_ALONG).contains(&along) && across.abs() <= 6 {
            let border = along == FRAME_ALONG - 6 || across.abs() == 6;
            return if border {
                Cell::ChiseledLimestone
            } else {
                Cell::PolishedLimestone
            };
        }
        if along == FRAME_ALONG && across.abs() <= OPENING_HALF {
            return Cell::Gold;
        }
        if (FRAME_ALONG..=FRAME_ALONG + 1).contains(&along) && across.abs() <= 6 {
            return Cell::ChiseledLimestone;
        }
        if let Some(cell) = islet_stream(along, across) {
            return cell;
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
        let wobble = (hash(x, z, (h as u32).wrapping_add(40)) % 3) as f32 * 0.3;
        (dx * dx + dz * dz) / 30.0 + dh * dh / 11.0 <= 1.0 - wobble * 0.15
    };
    if leaf(x, h, z) {
        return Some(
            if hash(x, z, (h as u32).wrapping_add(50)).is_multiple_of(4) {
                Cell::AppleLeaves
            } else {
                Cell::Leaves
            },
        );
    }
    let (dx, dz) = (x as f32 - 0.5, z as f32 - 0.5);
    if leaf(x, h + 1, z) && (dx * dx + dz * dz) > 6.0 && hash(x, z, 60).is_multiple_of(5) {
        return Some(Cell::HangingLantern);
    }
    None
}

/// The halos of the monument, floating flat one over the other round the Star: their radius,
/// the height of their middle over the Heart and their width, of gold rimmed with snow for the
/// first and of ice for the second, studded with light.
const HALOS: [(f32, i32, f32); 2] = [(12.0, 40, 1.1), (8.0, 27, 0.9)];
/// The Star of the Heart: the height of its middle over the Heart, its half width and its half
/// height.
const STAR_H: f32 = 40.0;
const STAR_RADIUS: f32 = 7.0;
const STAR_HALF: f32 = 12.0;

/// The monument of the Heart over the crystal, `(x, z)` from its centre and `h` over its top: its
/// halos with a lantern of each islet's colour hanging under the first, and the Star.
fn monument(x: i32, h: i32, z: i32) -> Option<Cell> {
    if h < 20 {
        return None;
    }
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    let r = (fx * fx + fz * fz).sqrt();
    let degrees = fz.atan2(fx).to_degrees().rem_euclid(360.0);
    for (index, (radius, level, width)) in HALOS.into_iter().enumerate() {
        if (r - radius).abs() > width {
            continue;
        }
        // a stud of light between two islets' lanterns
        let stud =
            (degrees - FIRST_SLOT_DEGREES - SLOT_DEGREES / 2.0).rem_euclid(SLOT_DEGREES) < 3.6;
        if h == level {
            return Some(match index {
                _ if stud => Cell::Glowcrystal,
                0 if (r - radius).abs() > width - 0.6 => Cell::Snow,
                0 => Cell::Gold,
                _ => Cell::Ice,
            });
        }
        // a lantern of each islet's colour hangs under the first, toward it
        if index == 0 && h == level - 1 && (r - radius).abs() <= 0.5 {
            for islet in &ISLETS {
                let toward = islet.angle().to_degrees().rem_euclid(360.0);
                let off = (degrees - toward + 180.0).rem_euclid(360.0) - 180.0;
                if off.abs() < 2.4 {
                    return Some(Cell::HangingColouredLantern(islet.colour));
                }
            }
        }
    }
    star(fx, h, fz)
}

/// The Star of the Heart at `(fx, h, fz)`, if it is there: a great gem of two points, its shell
/// of snow with ribs of gold down the edges of its upper point, of ice at its lower point, lit at
/// both tips.
fn star(fx: f32, h: i32, fz: f32) -> Option<Cell> {
    let dh = h as f32 - STAR_H;
    let shape =
        |fx: f32, dh: f32, fz: f32| (fx.abs() + fz.abs()) / STAR_RADIUS + dh.abs() / STAR_HALF;
    if shape(fx, dh, fz) > 1.0 {
        let tip = (STAR_H + STAR_HALF).round() as i32 + 2;
        return (h == tip && fx.abs() < 1.0 && fz.abs() < 1.0).then_some(Cell::Glowcrystal);
    }
    let shell = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
        .iter()
        .any(|&(ox, oz)| shape(fx + ox, dh, fz + oz) > 1.0)
        || shape(fx, dh + 1.0, fz) > 1.0
        || shape(fx, dh - 1.0, fz) > 1.0;
    if !shell {
        // white, seen through the ice
        return Some(Cell::Snow);
    }
    Some(if dh < -STAR_HALF * 0.75 {
        Cell::Glowcrystal
    } else if dh < -STAR_HALF * 0.35 {
        Cell::Ice
    } else if fx.abs() < 0.6 || fz.abs() < 0.6 {
        Cell::Gold
    } else {
        Cell::Snow
    })
}

/// A vine hanging under an island, under its lowest cell `bottom`, at `y`, if one is there.
fn hanging_vine(x: i32, y: i32, z: i32, bottom: i32) -> Option<Cell> {
    let length = (hash(x, z, 77) % 6) as i32;
    (y < bottom && y >= bottom - length && !hash(x, z, 78).is_multiple_of(3))
        .then_some(Cell::CaveVine)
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
    if hall_record_cells().any(|(px, pz, height)| (px, pz) == (x, z) && h <= height) {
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

/// The frame of a portal of `colour`, `h` over the top of its islet, `along` its way and `across`
/// from its middle: a great round arch of white stone three deep on a band of gold, the trim of the mode's colour
/// round its opening and round the sunburst over it, a keystone of gold, a gem of the mode's
/// colour floating over it, and on each side a beacon of the mode's colour with its lantern.
fn frame(colour: u8, along: i32, across: i32, h: i32) -> Option<Cell> {
    let d = along - FRAME_ALONG;
    let c = across.abs();
    if d.abs() > 1 || c > FRAME_HALF + 1 || !(1..=19).contains(&h) {
        return None;
    }
    // the beacons on its sides
    if c == FRAME_HALF + 1 {
        return (d == 0)
            .then_some(match h {
                1 => Some(Cell::ChiseledLimestone),
                2..=9 => Some(Cell::PolishedLimestone),
                10 => Some(Cell::Gold),
                11..=12 => Some(Cell::Concrete(colour)),
                13 => Some(Cell::ColouredLantern(colour)),
                _ => None,
            })
            .flatten();
    }
    // the gem floating over the keystone
    if d.abs() + c + (h - 18).abs() <= 1 {
        return Some(if (d, c, h) == (0, 0, 18) {
            Cell::Glowcrystal
        } else {
            Cell::Concrete(colour)
        });
    }
    // the arch over the opening, round its top `OPENING_HEIGHT` up: how far from its centre
    let round = ((c * c + (h - OPENING_HEIGHT).max(0).pow(2)) as f32).sqrt();
    let opening = OPENING_HALF as f32 + 0.5;
    if h <= OPENING_HEIGHT && c <= OPENING_HALF {
        return Some(Cell::Keep);
    }
    if round <= opening + 1.0 {
        if d != 0 {
            return None;
        }
        // the trim of colour, round the opening and round the sunburst of white and gold
        return Some(if round > opening || h <= OPENING_HEIGHT {
            Cell::Concrete(colour)
        } else if round < 1.5 {
            Cell::Gold
        } else if c == 0 || c == h - OPENING_HEIGHT {
            Cell::Concrete(colour)
        } else {
            Cell::Concrete(WHITE)
        });
    }
    if round <= opening + 3.0 || (h <= OPENING_HEIGHT && c <= FRAME_HALF) {
        let top = round > opening + 2.0 && h > OPENING_HEIGHT;
        return Some(match h {
            1 => Cell::ChiseledLimestone,
            2 if d == -1 => Cell::Gold,
            _ if c == 0 => Cell::Gold,
            _ if top => Cell::ChiseledLimestone,
            _ => Cell::PolishedLimestone,
        });
    }
    None
}

/// Where the two trees of an islet stand, `(along, across)`, on the sides of its signature.
const ISLET_TREES: [(i32, i32); 2] = [(SIG, 12), (SIG, -12)];

/// What stands on an islet, `h` over its top: its host's posts, the lanterns of its plaza, its
/// signature and its trees.
fn islet_building(islet: &Islet, along: i32, across: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    let (host_along, host_across) = islet.host_cell();
    if (along - host_along).abs() == 2 && across == host_across {
        return post_cell(h, islet.colour);
    }
    // a lantern of its colour on each front corner of the plaza
    if along == FRAME_ALONG - 6 && across.abs() == 6 {
        return post_cell(h, islet.colour);
    }
    signature(islet, along, across, h, x, z).or_else(|| {
        // but those a jetty stands by
        ISLET_TREES
            .iter()
            .filter(|&&(ta, tc)| islet.jetty_rim(ta, tc) < -JETTY_TREE_ROOM)
            .find_map(|&(ta, tc)| small_tree(along - ta, h, across - tc))
    })
}

/// The pond of an islet and the stream from it to its waterfall, on its top `(along, across)`:
/// water, or the stone round it.
fn islet_stream(along: i32, across: i32) -> Option<Cell> {
    let (a, c) = (along - SIG - 2, across - FALL_ACROSS);
    let r = ((a * a + c * c) as f32).sqrt();
    if r <= 1.9 || (a >= 0 && c.abs() <= 1) {
        return Some(Cell::Water);
    }
    if r <= 2.9 || (a >= 0 && c.abs() <= 2) {
        return Some(Cell::PolishedLimestone);
    }
    None
}

/// Whether the cell `(along, across)` of an islet's frame is where its waterfall pours, past the
/// back edge of the islet.
fn islet_fall(along: i32, across: i32) -> bool {
    along > SIG && (across - FALL_ACROSS).abs() <= 1
}

/// Shrinks `v` by two thirds, towards 0: what draws a shape made at its scale half as big again.
fn shrink(v: i32) -> i32 {
    v.signum() * ((2 * v.abs() + 1) / 3)
}

/// The ground an islet's signature lays on its top, `(a, c)` from the centre of its signature,
/// if any.
fn signature_ground(islet: &Islet, along: i32, across: i32) -> Option<Cell> {
    let (a, c) = (along - SIG, across);
    let r = ((a * a + c * c) as f32).sqrt();
    match islet.game {
        // the pitch of The Pass, its lines of white
        "pass" => {
            if !(-6..=7).contains(&a) || c.abs() > 6 {
                return None;
            }
            let line = a == -6 || a == 7 || c.abs() == 6 || a == 0 || (r - 3.0).abs() < 0.5;
            Some(if line {
                Cell::Concrete(WHITE)
            } else {
                Cell::Grass
            })
        }
        // the floor of The Cage
        "arena" if r <= 7.5 => Some(if a == 0 || c == 0 {
            Cell::Concrete(RED)
        } else {
            Cell::PolishedLimestone
        }),
        // the runway of The Skyway, up to its ramp
        "skyway" if (-7..=-5).contains(&a) && c.abs() <= 1 => Some(Cell::PolishedLimestone),
        // the shaft of The Descent and its rim
        "descent" if r <= 3.0 => Some(Cell::Keep),
        "descent" if r <= 4.5 => Some(Cell::ChiseledLimestone),
        game => outer::ground(game, a, c),
    }
}

/// What an islet's signature puts at or under its top, `h` over it, where it digs into it: the
/// shaft of The Descent.
fn signature_below(islet: &Islet, along: i32, across: i32, h: i32) -> Option<Cell> {
    if h > 0 {
        return None;
    }
    let (a, c) = (along - SIG, across);
    match islet.game {
        "descent" => descent_shaft(a, c, h),
        game => outer::below(game, a, c, h),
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
        } else if hash(a, c, (h as u32).wrapping_add(70)).is_multiple_of(4) {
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
    let (a, c) = (along - SIG, across);
    match islet.game {
        "replica" => replica(a, c, h),
        "floor" => collapse(a, c, h, x, z),
        "course" => maze(a, c, h),
        "wall" => wall(a - 3, c, h),
        "pass" => pitch(a, c, h, x, z),
        "arena" => cage(a, c, h),
        "skyway" => skyway(a, c, h),
        "descent" => descent(a, c, h),
        "bedwars" => bedwars(a, c, h),
        // turned a quarter, its long arm across the way: seen from the Heart, a wide island
        "skyblock" => skyblock(c, a, h),
        game => outer::signature(game, a, c, h),
    }
}

/// Replica: a giant of blocks half built, facing the Heart, scaffolds on its unfinished side,
/// and cubes of colour floating around it, `(a, c)` from the centre of its body; drawn at two
/// thirds of its size and grown half as big again.
fn replica(a: i32, c: i32, h: i32) -> Option<Cell> {
    // the floating cubes
    for (ca, cc, ch, colour) in [
        (-5, -11, 21, PINK),
        (2, -12, 13, LIGHT_BLUE),
        (4, 11, 29, LIME),
        (-3, 12, 9, MAGENTA),
        (5, -6, 31, ORANGE),
    ] {
        if (0..2).contains(&(a - ca)) && (0..2).contains(&(c - cc)) && (0..2).contains(&(h - ch)) {
            return Some(Cell::Concrete(colour));
        }
    }
    replica_body(shrink(a), shrink(c), shrink(h - 1) + 1)
}

/// The giant of Replica and its scaffold, at two thirds of their size.
fn replica_body(a: i32, c: i32, h: i32) -> Option<Cell> {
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
    let unfinished = c > 0 && h >= 10 && !hash(a, c, (h as u32).wrapping_add(90)).is_multiple_of(3);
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
    // a lantern on each corner of the top deck
    if h == 19 && a.abs() == 3 && (c == 3 || c == 7) {
        return Some(Cell::ColouredLantern(YELLOW));
    }
    None
}

/// Collapse: floors of colour floating one over the other, crumbling, each with a heart of light,
/// and their fallen blocks under them, `(a, c)` from their centre.
fn collapse(a: i32, c: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    for (floor, radius, colour) in [
        (6, 7.5, LIGHT_BLUE),
        (11, 6.2, WHITE),
        (16, 5.0, PINK),
        (21, 3.8, YELLOW),
        (26, 2.5, LIME),
    ] {
        if h == floor && r <= radius {
            if r < 1.0 {
                return Some(Cell::Glowcrystal);
            }
            let crumbled = hash(x, z, floor as u32).is_multiple_of(5)
                || (r > radius - 1.2
                    && hash(x, z, (floor as u32).wrapping_add(1)).is_multiple_of(3));
            return (!crumbled).then_some(Cell::Concrete(colour));
        }
        let fallen = h == floor - 2 - (hash(x, z, (floor as u32).wrapping_add(2)) % 3) as i32;
        if fallen && r <= radius && hash(x, z, (floor as u32).wrapping_add(3)).is_multiple_of(13) {
            return Some(Cell::Concrete(colour));
        }
    }
    None
}

/// The steps of the parkour of The Maze, round a column: where each stands, `(a, c)` from the
/// column and its top `h` over the islet's top. The last is the middle of a landing of 3 by 3.
pub fn maze_steps() -> Vec<(i32, i32, i32)> {
    let mut steps: Vec<(i32, i32, i32)> = Vec::new();
    for k in 0..30 {
        let angle = (200.0 + 28.0 * k as f32).to_radians();
        let (a, c) = (
            (6.0 * angle.cos()).round() as i32,
            (6.0 * angle.sin()).round() as i32,
        );
        let h = 1 + k * 3 / 4;
        steps.push((a, c, h));
    }
    steps
}

/// The platforms of two by two floating on from the top of the parkour of The Maze, winding
/// higher into the sky, for the eye: `(a, c, h)` of the corner of each.
fn maze_sky() -> [(i32, i32, i32); 9] {
    let mut blocks = [(0, 0, 0); 9];
    let &(_, _, top) = maze_steps().last().unwrap_or(&(0, 0, 0));
    for (j, block) in blocks.iter_mut().enumerate() {
        let j = j as i32 + 1;
        let angle = (200.0 + 28.0 * 29.0 + 44.0 * j as f32).to_radians();
        let radius = 6.0 + j as f32 * 0.2;
        *block = (
            (radius * angle.cos()).round() as i32,
            (radius * angle.sin()).round() as i32,
            top + 1 + 2 * j,
        );
    }
    blocks
}

/// The Maze: a parkour in the air, steps of lime and white winding up round a tall column of
/// white stone to a landing of gold with a lantern on its corner, and on from it blocks floating
/// higher into the sky, `(a, c)` from the column.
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
    for (j, &(sa, sc, sh)) in maze_sky().iter().enumerate() {
        if (0..=1).contains(&(a - sa)) && (0..=1).contains(&(c - sc)) && h == sh {
            return Some(match j % 3 {
                2 => Cell::Glowcrystal,
                1 => Cell::Concrete(WHITE),
                _ => Cell::Concrete(LIME),
            });
        }
    }
    if a.abs() <= 1 && c.abs() <= 1 && h <= lh + 3 {
        return Some(match h {
            _ if h == lh + 3 => Cell::Glowcrystal,
            _ if h % 5 == 0 => Cell::Concrete(LIME),
            _ => Cell::PolishedLimestone,
        });
    }
    None
}

/// The holes of the wall of The Wall, by their shape: cells `(across, h)` of each, at two thirds
/// of the wall's size.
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

/// The Wall: a giant wall of white across the back of the islet, framed and striped in orange,
/// with holes of every shape, one a figure to walk through, and lanterns on its corners, `a`
/// along from it and `c` across.
fn wall(a: i32, c: i32, h: i32) -> Option<Cell> {
    if a != 0 || c.abs() > 14 || h > 21 {
        return None;
    }
    if h == 21 {
        return (c.abs() == 14).then_some(Cell::ColouredLantern(ORANGE));
    }
    if wall_hole(shrink(c), shrink(h - 1) + 1) {
        return None;
    }
    Some(if c.abs() == 14 || h == 20 || h % 6 == 1 && h > 1 {
        Cell::Concrete(ORANGE)
    } else {
        Cell::Concrete(WHITE)
    })
}

/// The Pass: the goals at both ends of the pitch, and a giant ball floating over its middle.
fn pitch(a: i32, c: i32, h: i32, x: i32, z: i32) -> Option<Cell> {
    if (a == -6 || a == 7) && c.abs() <= 3 {
        return match (c.abs(), h) {
            (3, 1..=4) | (0..=3, 4) => Some(Cell::Concrete(WHITE)),
            _ => None,
        };
    }
    let (fa, fc, dh) = (a as f32 - 0.5, c as f32, h as f32 - 22.0);
    let r = (fa * fa + fc * fc + dh * dh).sqrt();
    if r <= 4.6 {
        if r < 3.5 {
            return Some(Cell::Glowcrystal);
        }
        return Some(
            if hash(x, z, (h as u32).wrapping_add(100)).is_multiple_of(4) {
                Cell::Concrete(PINK)
            } else {
                Cell::Concrete(WHITE)
            },
        );
    }
    None
}

/// The height of the arches of the dome of The Cage over its centre, `r` from it.
fn cage_arch(r: f32) -> i32 {
    CAGE_RING + (9.0 * (1.0 - (r / 8.0).powi(2)).max(0.0).sqrt()).round() as i32
}

/// The height of the red ring on the bars of The Cage.
const CAGE_RING: i32 = 12;

/// The Cage: a ring of bars round a floor, its gate toward the Heart, red posts and a red ring
/// on them, and a dome of red arches over it with a light at its top, `(a, c)` from its centre.
fn cage(a: i32, c: i32, h: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    if (7.5..8.5).contains(&r) {
        if a < 0 && c.abs() <= 1 && h <= 6 {
            return None;
        }
        let post = a == 0 || c == 0 || a.abs() == c.abs();
        return match h {
            _ if h < CAGE_RING && post => Some(Cell::Concrete(RED)),
            _ if h < CAGE_RING => Some(Cell::Fence),
            CAGE_RING => Some(Cell::Concrete(RED)),
            _ => None,
        };
    }
    if (a, c) == (0, 0) {
        let top = cage_arch(0.0);
        return match h {
            _ if h == top + 1 => Some(Cell::Glowcrystal),
            _ if h == top + 2 => Some(Cell::ColouredLantern(RED)),
            _ if h == top => Some(Cell::Concrete(RED)),
            _ if h == top - 1 => Some(Cell::HangingColouredLantern(RED)),
            _ => None,
        };
    }
    if r < 8.0 && (a == 0 || c == 0 || a.abs() == c.abs()) {
        let (high, low) = (cage_arch(r - 0.7), cage_arch(r + 0.7));
        if (low..=high.max(low)).contains(&h) {
            return Some(Cell::Concrete(RED));
        }
    }
    None
}

/// The Skyway: a runway rising into a ramp toward a sky tower of white stone banded with
/// magenta, a glowing core and a lantern at its top, and over the ramp floating hoops of magenta
/// to fly through, `(a, c)` from the middle of the ramp.
fn skyway(a: i32, c: i32, h: i32) -> Option<Cell> {
    // the tower at the end of the ramp
    if (6..=8).contains(&a) && c.abs() <= 1 {
        return match h {
            1..=21 if (a, c) == (7, 0) => Some(Cell::Glowcrystal),
            1..=21 => Some(if h % 4 == 0 {
                Cell::Concrete(MAGENTA)
            } else {
                Cell::Limestone
            }),
            22 => Some(Cell::Concrete(MAGENTA)),
            23 if a == 7 || c == 0 => Some(Cell::Lamp),
            24 if (a, c) == (7, 0) => Some(Cell::ColouredLantern(MAGENTA)),
            _ => None,
        };
    }
    if !(-7..=5).contains(&a) || c.abs() > 3 {
        return None;
    }
    // the ramp, a block higher each block from the runway, its edges of magenta, on pillars
    let ramp = a + 5;
    if (-4..=5).contains(&a) && c.abs() <= 1 {
        if h == ramp {
            return Some(if c == 0 {
                Cell::PolishedLimestone
            } else {
                Cell::Concrete(MAGENTA)
            });
        }
        if c != 0 && a % 3 == 0 && (1..ramp).contains(&h) {
            return Some(Cell::Limestone);
        }
    }
    // the hoops floating over the ramp, upright across it
    for (along, centre) in [(-2, 8), (2, 12)] {
        if a == along {
            let r = ((c * c + (h - centre) * (h - centre)) as f32).sqrt();
            if (r - 2.5).abs() <= 0.5 {
                return Some(if (c + h).rem_euclid(2) == 0 {
                    Cell::Concrete(MAGENTA)
                } else {
                    Cell::StainedGlass(MAGENTA)
                });
            }
        }
    }
    None
}

/// The Descent: over its shaft, four obelisks of purple glass with glowing tips, and rings of
/// light floating over it, smaller as they rise, `(a, c)` from its centre.
fn descent(a: i32, c: i32, h: i32) -> Option<Cell> {
    let r = ((a * a + c * c) as f32).sqrt();
    let obelisk = a.abs() == 5 && c.abs() == 5;
    match h {
        1..=9 if obelisk => return Some(Cell::StainedGlass(PURPLE)),
        10 if obelisk => return Some(Cell::Glowcrystal),
        11 if obelisk => return Some(Cell::ColouredLantern(PURPLE)),
        1 if (3.0..=4.5).contains(&r) && !(a < 0 && c.abs() <= 1) => {
            return ((a + c).rem_euclid(3) == 0).then_some(Cell::ColouredLantern(PURPLE));
        }
        _ => {}
    }
    for (ring, radius) in [(14, 5.5), (20, 4.2), (26, 3.0), (31, 1.8)] {
        if h == ring && (r - radius).abs() <= 0.6 {
            return Some(if a == 0 || c == 0 {
                Cell::Glowcrystal
            } else {
                Cell::Concrete(PURPLE)
            });
        }
    }
    (h == 35 && (a, c) == (0, 0)).then_some(Cell::Glowcrystal)
}

/// The islets of Bed Wars, floating over its islet: by their centre `(a, c)`, the colour of their
/// team and their generator.
const BED_ISLETS: [(i32, i32, u8, Cell); 4] = [
    (0, 0, WHITE, Cell::DiamondBlock),
    (0, -9, RED, Cell::IronBlock),
    (0, 9, BLUE, Cell::IronBlock),
    (6, 0, YELLOW, Cell::Gold),
];
/// The height of their tops over the islet.
const BED_H: i32 = 15;

/// Bed Wars: small islets floating over the islet, each with a great bed of its team and its
/// generator, bridged to the one in the middle with its diamonds, `(a, c)` from it.
fn bedwars(a0: i32, c0: i32, h: i32) -> Option<Cell> {
    for (k, &(ca, cc, colour, generator)) in BED_ISLETS.iter().enumerate() {
        let (a, c) = (a0 - ca, c0 - cc);
        let r = ((a * a + c * c) as f32).sqrt();
        let radius = if k == 0 { 3.4 } else { 3.1 };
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
            2 if r <= radius - 1.4 => Some(Cell::Limestone),
            3 if r <= radius - 2.2 => Some(Cell::Limestone),
            4 if r <= 0.9 => Some(Cell::Glowcrystal),
            5 | 6 if r <= 0.5 && !hash(a0, c0, (h as u32).wrapping_add(3)).is_multiple_of(3) => {
                Some(Cell::CaveVine)
            }
            -1 if k == 0 && (a, c) == (0, 0) => Some(generator),
            -2 if k == 0 && (a, c) == (0, 0) => Some(Cell::Glowcrystal),
            // a great bed of two by four, its pillow white, its headboard of planks
            -1 if k > 0 && (0..=1).contains(&c) && (-1..=2).contains(&a) => {
                Some(Cell::Wool(if a == -1 { WHITE } else { colour }))
            }
            -1 | -2 if k > 0 && (0..=1).contains(&c) && a == -2 => Some(Cell::Planks),
            -1 if k > 0 && (a, c) == (1, -2) => Some(generator),
            -2 if k > 0 && (a, c) == (1, -2) => Some(Cell::ColouredLantern(colour)),
            _ => None,
        };
    }
    // the bridges, a line of wool from the middle to each
    if h == BED_H {
        let bridge = (a0 == 0 && c0.abs() <= 7) || (c0 == 0 && (0..=4).contains(&a0));
        if bridge {
            return Some(Cell::Wool(WHITE));
        }
    }
    None
}

/// The height of the grass of Skyblock's floating island over its islet: well clear of the
/// crown of the portal's frame, which hid it from the Heart at 12.
const SKYBLOCK_H: i32 = 20;

/// Whether the column `(a, c)`, from the corner of Skyblock's island, is in its L: a long arm
/// along `a` and a short one along `c` ([`signature`] lays `a` across the islet's way).
fn skyblock_l(a: i32, c: i32) -> bool {
    ((-5..=4).contains(&a) && (-5..=-2).contains(&c))
        || ((1..=4).contains(&a) && (-1..=5).contains(&c))
}

/// Skyblock: the L of grass a round begins on, floating over the islet on its dirt with a point
/// of stone under it, a little oak on the long arm with a chest beside it, and on the short arm
/// the cobblestone generator in its trough of stone, lava and water each side of the block it
/// makes, one more standing on it, `(a, c)` from the corner of the L.
fn skyblock(a: i32, c: i32, h: i32) -> Option<Cell> {
    let above = h - SKYBLOCK_H;
    if let Some(cell) = small_tree(a + 3, above, c + 4) {
        return Some(cell);
    }
    if !skyblock_l(a, c) {
        return None;
    }
    // the generator: water, the cobblestone it makes, lava, along the short arm
    let trough = a == 3 && (1..=3).contains(&c);
    let rim = (2..=4).contains(&a) && (0..=4).contains(&c) && !trough;
    match above {
        1 if (a, c) == (3, 2) => Some(Cell::Cobblestone),
        1 if (a, c) == (-1, -3) => Some(Cell::Chest),
        0 if (a, c) == (3, 1) => Some(Cell::Water),
        0 if (a, c) == (3, 2) => Some(Cell::Cobblestone),
        0 if (a, c) == (3, 3) => Some(Cell::Lava),
        0 if rim => Some(Cell::Stone),
        0 => Some(Cell::Grass),
        -1 | -2 if trough || rim => Some(Cell::Stone),
        -1 | -2 => Some(Cell::Dirt),
        // its point, narrower as it goes down, lit at its tip
        -3 if (-4..=3).contains(&a) && (-4..=4).contains(&c) => Some(Cell::Stone),
        -4 if (-2..=3).contains(&a) && (-3..=0).contains(&c) => Some(Cell::Stone),
        -5 if (a, c) == (1, -2) => Some(Cell::Glowcrystal),
        -6 | -7
            if (a, c) == (1, -2) && !hash(a, c, (h as u32).wrapping_add(5)).is_multiple_of(3) =>
        {
            Some(Cell::CaveVine)
        }
        _ => None,
    }
}

/// A mote of land floating off the islands: what stands on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crest {
    Tree,
    Crystal,
    Arch,
    Fall,
}

/// The motes, by the angle (in degrees) and the distance of their centre from the Heart's, the
/// height of their top over the Heart's, their radius and their crest: ten between the islets,
/// two over the Heart's edge, ten beyond the islets. None lies under a flight of the pads.
const MOTES: [(f32, f32, i32, f32, Crest); 22] = [
    (288.0, 58.0, 14, 4.5, Crest::Tree),
    (252.0, 60.0, 20, 3.5, Crest::Crystal),
    (216.0, 56.0, 9, 5.0, Crest::Arch),
    (180.0, 60.0, 17, 3.5, Crest::Tree),
    (144.0, 57.0, 11, 4.5, Crest::Fall),
    (108.0, 62.0, 22, 3.0, Crest::Crystal),
    (72.0, 58.0, 8, 4.5, Crest::Arch),
    (36.0, 60.0, 18, 4.0, Crest::Fall),
    (0.0, 57.0, 15, 3.5, Crest::Tree),
    (324.0, 56.0, 12, 3.5, Crest::Crystal),
    (288.0, 45.0, 30, 2.5, Crest::Crystal),
    (180.0, 45.0, 26, 2.5, Crest::Tree),
    (270.0, 117.0, 30, 5.5, Crest::Crystal),
    (234.0, 116.0, 20, 4.0, Crest::Tree),
    (198.0, 118.0, 32, 4.5, Crest::Arch),
    (162.0, 117.0, 24, 5.0, Crest::Fall),
    (126.0, 118.0, 18, 4.0, Crest::Crystal),
    (90.0, 116.0, 30, 4.5, Crest::Tree),
    (54.0, 118.0, 22, 5.0, Crest::Arch),
    (18.0, 117.0, 26, 4.0, Crest::Fall),
    (342.0, 118.0, 34, 5.0, Crest::Crystal),
    (306.0, 117.0, 28, 4.5, Crest::Tree),
];

/// The centre of the mote `index`, in blocks, and the height of its top.
fn mote_centre(index: usize) -> ([f32; 2], i32) {
    let (degrees, distance, top, _, _) = MOTES[index];
    let angle = degrees.to_radians();
    (
        [distance * angle.cos(), distance * angle.sin()],
        SURFACE_Y + top,
    )
}

/// The mote whose column `(x, z)` is, if any: its index, how far from its centre the column is,
/// and its edge towards it.
fn mote_of(x: i32, z: i32) -> Option<(usize, f32, f32)> {
    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
    (0..MOTES.len()).find_map(|index| {
        let ([cx, cz], _) = mote_centre(index);
        let (dx, dz) = (fx - cx, fz - cz);
        let from = (dx * dx + dz * dz).sqrt();
        let phase = index as f32;
        let edge = MOTES[index].3 + 0.6 * (3.0 * dz.atan2(dx) + phase).sin();
        // its fall, just past its edge, away from the Heart
        (from <= edge + 1.5).then_some((index, from, edge))
    })
}

/// A small tree, `(x, z)` from its trunk and `h` over the ground: a trunk of four and a round
/// crown of oak and apple leaves.
fn small_tree(x: i32, h: i32, z: i32) -> Option<Cell> {
    if (x, z) == (0, 0) && (1..=4).contains(&h) {
        return Some(Cell::Log);
    }
    let (dx, dh, dz) = (x as f32, h as f32 - 5.5, z as f32);
    if dx * dx + dz * dz + dh * dh * 1.6 <= 7.5 {
        return Some(
            if hash(x, z, (h as u32).wrapping_add(52)).is_multiple_of(4) {
                Cell::AppleLeaves
            } else {
                Cell::Leaves
            },
        );
    }
    None
}

/// Whether a body may not be in the cell: anything with a collision.
pub fn blocks_body(cell: Cell) -> bool {
    !matches!(
        cell,
        Cell::Keep
            | Cell::Flower(_)
            | Cell::CrystalCluster
            | Cell::Water
            | Cell::Lava
            | Cell::PressurePlate
            | Cell::CaveVine
    )
}

/// Whether a player may stand on the cell: a full block.
pub fn supports(cell: Cell) -> bool {
    blocks_body(cell)
        && !matches!(
            cell,
            Cell::Fence
                | Cell::Lantern
                | Cell::HangingLantern
                | Cell::ColouredLantern(_)
                | Cell::HangingColouredLantern(_)
                | Cell::Bedroll(_)
        )
}

/// Whether a player may stand with its feet in the cell `(x, y, z)`: ground under it, and
/// room for its body.
pub fn standable(x: i32, y: i32, z: i32) -> bool {
    supports(cell(x, y - 1, z)) && !blocks_body(cell(x, y, z)) && !blocks_body(cell(x, y + 1, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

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
                Cell::Keep | Cell::Glowcrystal | Cell::Ice | Cell::Snow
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
            let (tx, tz) = islet.world(FRAME_ALONG, OPENING_HALF + 1);
            assert_eq!(
                cell(tx, y + 1, tz),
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
            // its title floats high over it, near enough the spawn to be read (the lobby draws
            // the titles up to 256 blocks away)
            let [tx, ty, tz] = islet.title_at();
            assert!(ty > (islet.top() + 20) as f32);
            let far = ((tx - SPAWN[0]).powi(2) + (tz - SPAWN[2]).powi(2)).sqrt();
            assert!(far < 200.0, "{}: {far}", islet.game);
        }
        // every mode has its plinth in the Hall
        let plinths: HashSet<&str> = hall_plinths()
            .into_iter()
            .filter_map(|(_, _, slot)| match slot {
                HallSlot::Record(game) => Some(game),
                HallSlot::Crown => None,
            })
            .collect();
        for islet in ISLETS {
            assert!(plinths.contains(islet.game), "{}", islet.game);
        }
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

    pub(crate) fn reached() -> &'static HashSet<(i32, i32, i32)> {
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
        let (x, y, z) = feet_cell(ecole_door());
        assert!(reached.contains(&(x, y, z)), "the door of the École");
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
        let linked = |on: Isle, to: Isle| pads.iter().filter(|p| p.on == on && p.to == to).count();
        for slot in 0..INNER {
            let here = Isle::Islet(slot);
            let next = Isle::Islet((slot + 1) % INNER);
            for (a, b) in [(Isle::Heart, here), (here, next)] {
                assert_eq!(linked(a, b), 1, "{a:?} -> {b:?}");
                assert_eq!(linked(b, a), 1, "{b:?} -> {a:?}");
            }
        }
        // an islet of the outer ring and those of the inner ring on the sides of its gap, one
        // at least
        let mut outer_pads = 0;
        for (slot, islet) in ISLETS.iter().enumerate().skip(INNER) {
            let gap = islet.gap.unwrap();
            let here = Isle::Islet(slot);
            let sides: Vec<usize> = sides(islet).collect();
            assert!(!sides.is_empty(), "{}", islet.game);
            for side in sides {
                assert!(side == gap || side == (gap + 1) % INNER, "{}", islet.game);
                assert_eq!(linked(here, Isle::Islet(side)), 1, "{}", islet.game);
                assert_eq!(linked(Isle::Islet(side), here), 1, "{}", islet.game);
                outer_pads += 2;
            }
            assert_eq!(linked(Isle::Heart, here), 0, "{}", islet.game);
        }
        assert_eq!(pads.len(), 4 * INNER + outer_pads);
        // the pads are apart, none in another's 3 by 3
        for (i, a) in pads.iter().enumerate() {
            for b in &pads[i + 1..] {
                let apart = (a.at[0] - b.at[0]).abs().max((a.at[2] - b.at[2]).abs());
                assert!(apart >= 4, "{a:?} {b:?}");
            }
        }
    }

    /// Flies a player from `pad`, its keys pushing it at `keys` blocks a second across (as
    /// they do in the air), its inputs `lag` seconds behind the server's ticks, the lobby
    /// steering it each tick: where it ends, how many times it was put back on its way, and
    /// the lowest its feet went.
    fn fly_steered(pad: &Pad, keys: [f32; 2], lag: f32) -> ([f32; 3], u32, f32, Steer) {
        let frame = 1.0 / 60.0;
        let mut feet = pad.start_feet();
        let launch = pad.launch();
        let mut velocity = launch;
        let mut corrections = 0;
        let mut lowest = feet[1];
        for frame_index in 1..2000 {
            feet = [
                feet[0] + (velocity[0] + keys[0]) * frame,
                feet[1] + velocity[1] * frame - GRAVITY / 2.0 * frame * frame,
                feet[2] + (velocity[2] + keys[1]) * frame,
            ];
            velocity[1] -= GRAVITY * frame;
            // the ground of the landing's island stops it
            let landing = pad.landing_feet();
            let near = (feet[0] - landing[0]).powi(2) + (feet[2] - landing[2]).powi(2) < 9.0;
            if near && velocity[1] < 0.0 && feet[1] < landing[1] {
                feet[1] = landing[1];
                velocity = [0.0; 3];
            }
            lowest = lowest.min(feet[1]);
            // the server steers once a tick, three frames
            if frame_index % 3 != 0 {
                continue;
            }
            let elapsed = frame_index as f32 * frame + lag;
            match pad.steer(feet, elapsed) {
                Steer::Fly => {}
                Steer::Correct {
                    feet: to,
                    velocity: v,
                } => {
                    corrections += 1;
                    feet = to;
                    velocity = v;
                }
                end @ (Steer::Landed | Steer::Land { .. }) => {
                    if let Steer::Land { feet: to } = end {
                        feet = to;
                    }
                    return (feet, corrections, lowest, end);
                }
            }
        }
        panic!("{:?} -> {:?}: never landed", pad.on, pad.to);
    }

    #[test]
    fn a_pad_flight_left_alone_is_never_steered_and_lands_on_its_landing() {
        for pad in pads() {
            let (feet, corrections, _, end) = fly_steered(pad, [0.0, 0.0], 0.0);
            assert_eq!(corrections, 0, "{:?} -> {:?}", pad.on, pad.to);
            assert_eq!(end, Steer::Landed, "{:?} -> {:?}: {feet:?}", pad.on, pad.to);
        }
    }

    #[test]
    fn a_pad_flight_always_ends_on_its_landing_whatever_the_keys_and_the_lag() {
        // the keys of a sprint push about 5.6 blocks a second, to every side
        let pushes = [
            [5.6, 0.0],
            [-5.6, 0.0],
            [0.0, 5.6],
            [0.0, -5.6],
            [4.0, 4.0],
            [-4.0, 4.0],
        ];
        for pad in pads() {
            let landing = pad.landing_feet();
            for keys in pushes {
                for lag in [0.0, 0.25, 0.6] {
                    let (feet, _, lowest, _) = fly_steered(pad, keys, lag);
                    let across =
                        ((feet[0] - landing[0]).powi(2) + (feet[2] - landing[2]).powi(2)).sqrt();
                    assert!(
                        across <= LANDING_REACH && (feet[1] - landing[1]).abs() < 1.0,
                        "{:?} -> {:?}, keys {keys:?}, lag {lag}: {feet:?}",
                        pad.on,
                        pad.to
                    );
                    assert!(lowest > FALL_Y, "{:?} -> {:?}: fell", pad.on, pad.to);
                }
            }
        }
    }

    #[test]
    fn the_pad_of_collapse_to_the_heart_lands_where_the_server_tests_wait_for_it() {
        // `LOBBY_FLOOR_PAD` and `LOBBY_FLOOR_PAD_LANDING` of `server/tests/session.rs`
        let pad = pad_at([-44.5, 74.0, -60.5]).unwrap();
        assert_eq!((pad.on, pad.to), (Isle::Islet(1), Isle::Heart));
        assert_eq!(pad.start_feet(), [-44.5, 74.0, -60.5]);
        assert_eq!(pad.landing_feet(), [-11.5, 65.0, -15.5]);
    }

    #[test]
    fn a_pad_flight_that_lasts_too_long_is_put_on_its_landing() {
        let pad = &pads()[0];
        let stalled = pad.start_feet();
        let late = pad.flight_seconds() + FLIGHT_OVERDUE + 0.1;
        assert_eq!(
            pad.steer(stalled, late),
            Steer::Land {
                feet: pad.landing_feet()
            }
        );
        // short of it, a player still on the pad flies on
        assert_eq!(pad.steer(stalled, 0.05), Steer::Fly);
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
            let (x, z) = islet.world(SIG + a, c);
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
        let (x, z) = islet.world(SIG, 0);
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
        assert_eq!(plinths.len(), ISLETS.len() + 1);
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
    fn the_star_floats_over_the_tallest_crystal_and_under_it_the_spawn_is_open() {
        let tallest = SURFACE_Y + CRYSTAL_HEIGHT[CRYSTAL_HEIGHT.len() - 1];
        let mut star = 0;
        for x in -8..8 {
            for z in -8..8 {
                for y in SURFACE_Y + 1..=TOP {
                    let h = y - SURFACE_Y;
                    if star_at(x, h, z) {
                        assert!(y > tallest + 1, "({x}, {y}, {z})");
                        star += 1;
                    }
                }
            }
        }
        assert!(star > 300, "{star}");
        // its middle over the crystal, and the halos round it, all of the map
        let middle = SURFACE_Y + STAR_H as i32;
        assert!(matches!(
            cell(2, middle, 2),
            Cell::Snow | Cell::Ice | Cell::Gold
        ));
        let (radius, level, _) = HALOS[0];
        assert_ne!(cell(radius as i32, SURFACE_Y + level, 0), Cell::Keep);
        // the spawn sees the sky over it: nothing of the monument hangs low over it
        let (x, _, z) = feet_cell(SPAWN);
        for y in SURFACE_Y + 1..SURFACE_Y + 20 {
            assert_eq!(cell(x, y, z), Cell::Keep, "{y}");
        }
    }

    /// Whether the cell `(x, h, z)`, `h` over the Heart, is of the Star.
    fn star_at(x: i32, h: i32, z: i32) -> bool {
        star(x as f32 + 0.5, h, z as f32 + 0.5).is_some()
    }

    #[test]
    fn each_islet_pours_a_waterfall_off_its_back_into_the_clouds() {
        for islet in ISLETS {
            let fall = (SIG..SIG + 20).find(|&along| {
                let (x, z) = islet.world(along, FALL_ACROSS);
                (VEIL_TOP + 1..=islet.top()).all(|y| cell(x, y, z) == Cell::Water)
            });
            let along = fall.unwrap_or_else(|| panic!("the fall of {}", islet.game));
            let (x, z) = islet.world(along, FALL_ACROSS);
            assert_eq!(cell(x, VEIL_TOP, z), Cell::Keep, "{}", islet.game);
            // fed by the stream of its pond, on the islet
            let (px, pz) = islet.world(SIG + 2, FALL_ACROSS);
            assert_eq!(cell(px, islet.top(), pz), Cell::Water, "{}", islet.game);
            assert_eq!(
                cell(px, islet.top() - 1, pz),
                Cell::Limestone,
                "{}",
                islet.game
            );
        }
    }

    #[test]
    fn the_motes_of_land_float_off_the_islands_with_their_crests() {
        for (index, &(_, _, _, _, crest)) in MOTES.iter().enumerate() {
            let ([cx, cz], top) = mote_centre(index);
            let (x, z) = (cx.floor() as i32, cz.floor() as i32);
            let column = Column::at(x, z);
            assert_eq!(column.area, Area::Void, "mote {index}");
            assert!(
                matches!(cell(x, top, z), Cell::Grass | Cell::Moss | Cell::Water),
                "mote {index}: {:?}",
                cell(x, top, z)
            );
            let over = cell(x, top + 1, z);
            match crest {
                Crest::Tree => assert_eq!(over, Cell::Log, "mote {index}"),
                Crest::Crystal => assert!(
                    matches!(over, Cell::Glowcrystal | Cell::StainedGlass(_)),
                    "mote {index}"
                ),
                Crest::Arch | Crest::Fall => {}
            }
            // its point goes down under it, lit at its tip
            assert_ne!(cell(x, top - 2, z), Cell::Keep, "mote {index}");
            let ([x0, y0, z0], [x1, y1, z1]) = region();
            assert!((x0..=x1).contains(&x) && (z0..=z1).contains(&z) && (y0..=y1).contains(&top));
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
        let content = std::fs::read_dir("../../../../assets/content/rustcraft")
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect::<String>();
        let dyes = std::fs::read_to_string("../../../../assets/content/rustcraft/palette_dyes.ron")
            .unwrap();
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

    #[test]
    fn the_skyway_has_an_islet_and_its_ecole_stays_on_the_maze_islet() {
        let skyway = portal("skyway").unwrap();
        assert_eq!(skyway.name, "The Skyway");
        assert_eq!(game_name("skyway"), Some("The Skyway"));
        assert_eq!(game_name("course"), Some("The Maze"));
        assert_eq!(game_name("trapline"), None);
        assert_eq!(game_name("nope"), None);
        // its portal, south-east of the Heart (`server/tests/session.rs`), and its host
        assert_eq!(portal_at([52.5, 72.0, 71.5]), Some(skyway));
        assert_eq!(skyway.host_feet(), [42.5, 72.0, 68.5]);
        // the École is the Maze's, walked to from its frame along the terrace, where the
        // Skyway's gate stood, and no portal's
        let maze = &ISLETS[ECOLE_SLOT];
        assert_eq!(maze.game, "course");
        let y = maze.top() + 1;
        let reached = reached();
        for along in [FRAME_ALONG - 2, FRAME_ALONG] {
            for across in 8..=27 {
                let (wx, wz) = maze.world(along, across);
                let feet = [wx as f32 + 0.5, y as f32, wz as f32 + 0.5];
                assert_eq!(portal_at(feet), None, "the walk at {along}, {across}");
                assert!(!in_ecole(feet), "the walk at {along}, {across}");
                assert!(standable(wx, y, wz), "the walk at {along}, {across}");
                assert!(
                    reached.contains(&(wx, y, wz)),
                    "the walk at {along}, {across}"
                );
            }
        }
        let door = ecole_door();
        assert_eq!(portal_at(door), None);
        assert!(in_ecole(door));
    }

    #[test]
    fn the_rings_share_their_turn_evenly_and_their_islets_stand_apart() {
        // every islet of the inner ring `SLOT_DEGREES` from the last, the first north of the
        // Heart; those of the outer ring after them, each in a gap of its own
        assert_eq!(SLOT_DEGREES * INNER as f32, 360.0);
        assert_eq!(ISLETS[0].centre(), (0, -(RING as i32)));
        assert!(ISLETS[..INNER].iter().all(|islet| !islet.is_outer()));
        let gaps: HashSet<usize> = ISLETS[INNER..]
            .iter()
            .map(|islet| islet.gap.unwrap())
            .collect();
        assert_eq!(gaps.len(), ISLETS.len() - INNER);
        assert!(gaps.iter().all(|&gap| gap < INNER));
        let colours: HashSet<u8> = ISLETS[..INNER].iter().map(|islet| islet.colour).collect();
        assert_eq!(colours.len(), INNER, "a colour of its own for each islet");
        // a pad sends to the colour of its islet: those of an island differ, and none is the
        // Heart's white
        for on in std::iter::once(Isle::Heart).chain((0..ISLETS.len()).map(Isle::Islet)) {
            let mut seen = HashSet::new();
            for pad in pads().iter().filter(|pad| pad.on == on) {
                assert!(seen.insert(pad.to.colour()), "{on:?} -> {:?}", pad.to);
            }
            if let Some(islet) = on.islet() {
                assert_ne!(islet.colour, WHITE, "{}", islet.game);
            }
        }
        for (slot, islet) in ISLETS.iter().enumerate() {
            for other in &ISLETS[slot + 1..] {
                let ((ax, az), (bx, bz)) = (islet.centre(), other.centre());
                let apart = (((ax - bx).pow(2) + (az - bz).pow(2)) as f32).sqrt();
                // their widest edges and a gap a pad's flight crosses
                assert!(
                    apart - 2.0 * (ISLET + 1.6) > 10.0,
                    "{} and {}: {apart}",
                    islet.game,
                    other.game
                );
            }
            // each column is the islet of its angle
            let (cx, cz) = islet.centre();
            assert_eq!(Column::at(cx, cz).islet, islet, "{}", islet.game);
            assert_eq!(Column::at(cx, cz).area, Area::Islet, "{}", islet.game);
        }
    }

    #[test]
    fn the_paths_of_the_heart_to_the_pads_are_clear_of_its_places() {
        for (slot, islet) in ISLETS.iter().enumerate().take(INNER) {
            let angle = slot_angle(slot);
            for step in 0..=(HEART_PAD as i32 - PLAZA_RING as i32) * 2 {
                let along = PLAZA_RING + 0.5 * step as f32;
                for across in [-1.0f32, 0.0, 1.0] {
                    let (sin, cos) = angle.sin_cos();
                    let (x, z) = (
                        (along * cos - across * sin).floor() as i32,
                        (along * sin + across * cos).floor() as i32,
                    );
                    for y in SURFACE_Y + 1..=SURFACE_Y + 2 {
                        assert!(
                            !blocks_body(cell(x, y, z)),
                            "the path to {} at ({x}, {y}, {z}): {:?}",
                            islet.game,
                            cell(x, y, z)
                        );
                    }
                    assert!(supports(cell(x, SURFACE_Y, z)), "({x}, {z})");
                }
            }
        }
    }

    #[test]
    fn every_game_of_the_hubs_catalogue_has_an_islet_with_its_name() {
        let catalogue = std::fs::read_to_string("../../../../hub/network.example.toml").unwrap();
        let mut lines = catalogue.lines().map(str::trim);
        let mut games = Vec::new();
        while let Some(line) = lines.next() {
            if line != "[[games]]" {
                continue;
            }
            let field = |line: &str, key: &str| {
                line.strip_prefix(key)
                    .map(|rest| rest.trim_start_matches([' ', '=']).trim_matches('"'))
                    .map(str::to_string)
            };
            let id = lines.next().and_then(|line| field(line, "id")).unwrap();
            let name = lines.next().and_then(|line| field(line, "name")).unwrap();
            games.push((id, name));
        }
        assert!(!games.is_empty());
        for (game, name) in &games {
            assert_eq!(game_name(game), Some(name.as_str()), "{game}");
            assert_eq!(game_key(game), Some(format!("{game}.name")));
        }
        // and every islet is a game of the catalogue
        for islet in ISLETS {
            assert!(
                games.iter().any(|(game, _)| game == islet.game),
                "{}",
                islet.game
            );
        }
    }

    #[test]
    fn skyblock_has_an_islet_with_its_floating_island_and_its_generator() {
        let skyblock = portal("skyblock").unwrap();
        assert_eq!(skyblock.name, "Skyblock");
        assert_eq!(skyblock.host, "farmer");
        assert_eq!(game_name("skyblock"), Some("Skyblock"));
        assert_eq!(game_key("skyblock").as_deref(), Some("skyblock.name"));
        // its signature: grass, a tree, the generator's water, cobblestone and lava, a chest
        let mut found = HashSet::new();
        for along in SIG - 8..=SIG + 8 {
            for across in -8..=8 {
                let (x, z) = skyblock.world(along, across);
                for y in skyblock.top() + 1..=skyblock.top() + SKYBLOCK_H + 9 {
                    found.insert(cell(x, y, z));
                }
            }
        }
        for wanted in [
            Cell::Grass,
            Cell::Dirt,
            Cell::Log,
            Cell::Leaves,
            Cell::Water,
            Cell::Cobblestone,
            Cell::Lava,
            Cell::Stone,
            Cell::Chest,
        ] {
            assert!(found.contains(&wanted), "{wanted:?}");
        }
        // the lava and the water are walled in: nothing of them flows off the island
        for along in SIG - 8..=SIG + 8 {
            for across in -8..=8 {
                let (x, z) = skyblock.world(along, across);
                let y = skyblock.top() + SKYBLOCK_H;
                if matches!(cell(x, y, z), Cell::Lava | Cell::Water) {
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, -1, 0)] {
                        assert!(
                            blocks_body(cell(x + dx, y + dy, z + dz)),
                            "beside the fluid at ({x}, {y}, {z})"
                        );
                    }
                }
            }
        }
        let (en, fr) = (lang("en"), lang("fr"));
        for key in [
            "lobby.card.skyblock.two",
            "lobby.card.skyblock.six",
            "lobby.portal.skyblock",
            "lobby.queue.skyblock",
        ] {
            assert!(
                en.contains(&format!("\"{key}\":")) && fr.contains(&format!("\"{key}\":")),
                "{key}"
            );
        }
    }

    /// The lines of a language file, `assets/lang/<language>.ron`.
    fn lang(language: &str) -> String {
        std::fs::read_to_string(format!("../../../../assets/lang/{language}.ron")).unwrap()
    }

    #[test]
    fn the_ecole_has_a_station_per_move_with_its_sign_and_its_gold_target() {
        let ids: HashSet<&str> = Station::ALL.iter().map(|station| station.id()).collect();
        assert_eq!(ids.len(), 9);
        let (en, fr) = (lang("en"), lang("fr"));
        for key in [
            "lobby.ecole",
            "lobby.ecole_hint",
            "lobby.portal.skyway",
            "lobby.queue.skyway",
        ] {
            assert!(
                en.contains(&format!("\"{key}\":")) && fr.contains(&format!("\"{key}\":")),
                "{key}"
            );
        }
        let door = ecole_door();
        assert!(in_ecole(door));
        assert!(!in_ecole(SPAWN));
        for station in Station::ALL {
            // its sign and its hint, in English and in French
            for key in [
                format!("lobby.ecole.{}", station.id()),
                format!("lobby.ecole.{}_hint", station.id()),
            ] {
                assert!(en.contains(&format!("\"{key}\":")), "{key}");
                assert!(fr.contains(&format!("\"{key}\":")), "{key}");
            }
            // its target, gold, stood on, in the École and well within the terrace
            let [x, y, z] = station.target_cell();
            assert_eq!(cell(x, y, z), Cell::Gold, "{station:?}");
            assert!(standable(x, y + 1, z), "{station:?}");
            let feet = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
            assert!(in_ecole(feet), "{station:?}");
            let (along, across) = ISLETS[ECOLE_SLOT].local(x, z);
            assert!(ecole::terrace_rim(along, across) >= 2.0, "{station:?}");
            // its sign floats over open air near it, or for the glide over its tower
            let [sx, sy, sz] = station.sign_at();
            let far = ((sx - x as f32).powi(2) + (sz - z as f32).powi(2)).sqrt();
            assert!(far < 8.0 || station == Station::Glide, "{station:?}: {far}");
            let at = (sx.floor() as i32, sy.floor() as i32, sz.floor() as i32);
            assert!(!blocks_body(cell(at.0, at.1, at.2)), "{station:?}");
            // its gear, handed in its box, in the École
            if let Some((gear, [a, c, h])) = station.hands() {
                for along in a.0..=a.1 {
                    for across in c.0..=c.1 {
                        let feet =
                            ISLETS[ECOLE_SLOT].point(along as f32, across as f32, (h.0 - 1) as f32);
                        assert_eq!(gear_at(feet), Some(gear), "{station:?}");
                        assert!(in_ecole(feet), "{station:?}");
                    }
                }
            }
        }
        // no gear but at its stations
        assert_eq!(gear_at(door), None);
        let handed: Vec<Gear> = Station::ALL
            .iter()
            .filter_map(|station| station.hands().map(|(gear, _)| gear))
            .collect();
        assert_eq!(handed, [Gear::IceAxes, Gear::Grapple, Gear::Wings]);
        // the body lent from the door, each station's gear beside it, the axes in place of the
        // knee pads: four passive accessories at most
        assert_eq!(loadout(0), BODY);
        assert_eq!(
            loadout(Gear::Grapple.bit()),
            [
                "chain_grapple",
                "slide_greaves",
                "grip_gloves",
                "crampon_soles",
                "knee_pads"
            ]
        );
        let all = Gear::ALL.iter().fold(0, |bits, gear| bits | gear.bit());
        assert_eq!(
            loadout(all),
            [
                "ice_axe",
                "chain_grapple",
                "elytra",
                "slide_greaves",
                "grip_gloves",
                "crampon_soles"
            ]
        );
        // the door is reached from the spawn, and the stations walked to from it
        let reached = reached();
        let (dx, dy, dz) = feet_cell(door);
        assert!(reached.contains(&(dx, dy, dz)));
        for station in [
            Station::Slide,
            Station::Roll,
            Station::Grapple,
            Station::Zipline,
            Station::Glide,
        ] {
            let [x, y, z] = station.target_cell();
            assert!(reached.contains(&(x, y + 1, z)), "{station:?}");
        }
    }

    /// The cell `(along, across)` of The Maze's islet, `h` over its top.
    fn ecole(along: i32, across: i32, h: i32) -> Cell {
        let islet = &ISLETS[ECOLE_SLOT];
        let (x, z) = islet.world(along, across);
        cell(x, islet.top() + h, z)
    }

    #[test]
    fn the_stations_of_the_ecole_ask_their_move_and_drop_nobody_into_the_void() {
        // the slide: a trench of four, two deep, floored
        for across in 17..=20 {
            assert!(!blocks_body(ecole(6, across, 0)) && !blocks_body(ecole(6, across, -1)));
            assert!(supports(ecole(6, across, -2)));
        }
        assert!(supports(ecole(6, 16, 0)) && supports(ecole(6, 21, 0)));
        // the mantle: a wall of two
        assert!(supports(ecole(6, 25, 1)) && supports(ecole(6, 25, 2)));
        assert!(!blocks_body(ecole(6, 25, 3)) && !blocks_body(ecole(6, 24, 1)));
        // the roll: a drop of five off the belvedere, onto its gold
        assert!(supports(ecole(10, 20, 5)) && !blocks_body(ecole(9, 20, 1)));
        // the kick: a chimney two wide between walls of four, open on the path
        for h in 1..=4 {
            assert!(supports(ecole(11, 26, h)) && supports(ecole(11, 29, h)));
            assert!(supports(ecole(13, 27, h)));
            for across in 27..=28 {
                assert!(!blocks_body(ecole(11, across, h)) && !blocks_body(ecole(9, across, h)));
            }
        }
        assert!(!blocks_body(ecole(13, 27, 5)));
        // the ice wall: six of ice, open before it
        for h in 1..=6 {
            assert_eq!(ecole(11, 33, h), Cell::Ice);
            assert!(!blocks_body(ecole(11, 32, h)));
        }
        // the grapple: an anchor over the middle of a trench of five, floored
        assert_eq!(ecole(-4, 31, 6), Cell::IronBlock);
        for across in 29..=33 {
            assert!(!blocks_body(ecole(-4, across, 0)) && supports(ecole(-4, across, -2)));
            for h in 1..=5 {
                assert!(!blocks_body(ecole(-4, across, h)));
            }
        }
        // the bounce: a cap beside the belvedere
        assert_eq!(ecole(11, 24, 0), Cell::BounceCap);
        assert!(!blocks_body(ecole(11, 24, 1)));
        // the zipline: from the belvedere down to its post by the path, nothing in the way
        let [top, bottom] = zipline_posts();
        for [x, y, z] in [top, bottom] {
            assert_eq!(cell(x, y, z), Cell::ZiplinePost);
            assert!(supports(cell(x, y - 1, z)));
        }
        let length = ((0..3).map(|i| (top[i] - bottom[i]).pow(2)).sum::<i32>() as f32).sqrt();
        assert!((3.0..=48.0).contains(&length), "{length}");
        for step in 1..20 {
            let t = step as f32 / 20.0;
            let at = (0..3).map(|i| top[i] as f32 + 0.5 + (bottom[i] - top[i]) as f32 * t);
            let at: Vec<i32> = at.map(|v| v.floor() as i32).collect();
            let found = cell(at[0], at[1], at[2]);
            assert!(
                !blocks_body(found) || found == Cell::ZiplinePost,
                "{at:?}: {found:?}"
            );
        }
        // the glide: a tower of six, a stair of one a step up it, a parapet over the void, and
        // its lane down to the landing open over the path
        assert!(supports(ecole(6, 36, 6)));
        assert_eq!(ecole(6, 38, 7), Cell::Fence);
        for across in 29..=34 {
            assert!(standable_at(3, across, across - 28 + 1));
        }
        for across in 15..=34 {
            for h in 3..=8 {
                assert!(!blocks_body(ecole(6, across, h)), "{across} {h}");
            }
        }
        // nothing of the École stands off its terrace, and the terrace ends before the void on
        // the sides of its stations
        let islet = &ISLETS[ECOLE_SLOT];
        for along in -12..=20 {
            for across in 14..=44 {
                let (x, z) = islet.world(along, across);
                let rim = ecole::terrace_rim(along, across);
                let ground = cell(x, islet.top(), z) != Cell::Keep;
                let main = Column::at(x, z).from_islet <= Column::at(x, z).islet_edge;
                if rim < 0.0 && !main {
                    for h in 1..=8 {
                        assert_eq!(
                            cell(x, islet.top() + h, z),
                            Cell::Keep,
                            "({along}, {across})"
                        );
                    }
                }
                if rim >= 0.0 {
                    assert!(ground || ecole::ecole_cell(along, across, 0) == Some(Cell::Keep));
                }
            }
        }
    }

    /// Whether a player may stand at `(along, across)` of The Maze's islet, its feet `h` over its
    /// top.
    fn standable_at(along: i32, across: i32, h: i32) -> bool {
        let islet = &ISLETS[ECOLE_SLOT];
        let (x, z) = islet.world(along, across);
        standable(x, islet.top() + h, z)
    }

    #[test]
    fn the_side_panel_fits_its_lines_and_names_the_most_played_games_first() {
        // the lines of a side panel the host shows, and the characters of each
        // (`SIDEBAR_LINES` and `SIDEBAR_CHARS` of `server/src/mods/host.rs`)
        const SIDEBAR_CHARS: usize = 40;
        let games: Vec<&str> = ISLETS.iter().map(|islet| islet.game).collect();
        let game_line = |line: &str| {
            games.iter().find_map(|game| {
                let prefix = super::lang("lobby.sidebar.game", &[game, &format!("{game}.name")]);
                line.strip_prefix(&prefix)
                    .and_then(|rest| rest.strip_prefix('\u{1F}'))
                    .and_then(|count| count.parse::<u32>().ok())
                    .map(|count| (*game, count))
            })
        };
        // one game played by many, one by a few, the others by nobody
        let playing = |game: &str| match game {
            "skyblock" => 999,
            "pit" => 3,
            _ => 0,
        };
        for record in [
            None,
            Some(Err(())),
            Some(Ok((u64::MAX, u32::MAX, u32::MAX))),
        ] {
            for queued in [None, Some(("skyway", false)), Some(("course", true))] {
                let lines = sidebar(record, 12, queued, playing);
                assert!(lines.len() <= SIDEBAR_LINES, "{lines:#?}");
                // a line of the lang files is cut by each client once translated; its
                // arguments here stay short
                for line in &lines {
                    assert!(line.chars().count() <= 2 * SIDEBAR_CHARS, "{line}");
                }
                let shown: Vec<(&str, u32)> = lines.iter().filter_map(|l| game_line(l)).collect();
                assert_eq!(shown.first(), Some(&("skyblock", 999)), "{lines:#?}");
                assert_eq!(shown.get(1), Some(&("pit", 3)), "{lines:#?}");
                for &(game, count) in &shown {
                    assert_eq!(count, playing(game), "{game}");
                }
                // those left out are counted
                let left = games.len() - shown.len();
                if left > 0 {
                    let more = super::lang("lobby.sidebar.more", &[&left.to_string()]);
                    assert_eq!(lines.last(), Some(&more), "{lines:#?}");
                }
                let status = match queued {
                    None => None,
                    Some(("skyway", false)) => {
                        Some(super::lang("lobby.sidebar.looking", &["skyway.name"]))
                    }
                    Some(_) => Some(super::lang("lobby.sidebar.starting", &["course.name"])),
                };
                if let Some(status) = status {
                    assert!(lines.contains(&status), "{lines:#?}");
                }
            }
        }
    }

    /// The rules of a zipline, as the game's: a body `BODY_HEIGHT` tall (`PLAYER_HEIGHT`) and
    /// `2 * BODY_HALF` wide, its hands `HANDS_ABOVE_HEAD` over its head (`ZIP_HANDS_ABOVE_HEAD`),
    /// catching a cable within `ZIP_GRAB` of them (`ZIP_GRAB`); a cable tied `ZIP_TIE` up its
    /// posts (`ZIPLINE_TIE_HEIGHT`), hung from `ZIP_END_CLEAR` away from them
    /// (`ZIPLINE_END_CLEAR`); a post `2 * POST_HALF` wide (`zipline_post` in `ziplines.ron`).
    const BODY_HEIGHT: f32 = 1.8;
    const BODY_HALF: f32 = 0.3;
    const HANDS_ABOVE_HEAD: f32 = 0.3;
    const ZIP_GRAB: f32 = 1.6;
    const ZIP_TIE: f32 = 0.9;
    const ZIP_END_CLEAR: f32 = 0.8;
    const POST_HALF: f32 = 0.1875;

    /// Whether a body with its feet at `feet` overlaps a block: a post by its thin box.
    fn body_blocked(feet: [f32; 3]) -> bool {
        const EPS: f32 = 1e-3;
        let min = [feet[0] - BODY_HALF, feet[1], feet[2] - BODY_HALF];
        let max = [
            feet[0] + BODY_HALF,
            feet[1] + BODY_HEIGHT,
            feet[2] + BODY_HALF,
        ];
        let cells = |i: usize| (min[i] + EPS).floor() as i32..=(max[i] - EPS).floor() as i32;
        for x in cells(0) {
            for y in cells(1) {
                for z in cells(2) {
                    let found = cell(x, y, z);
                    let clear = BODY_HALF + POST_HALF - EPS;
                    let beside_post = found == Cell::ZiplinePost
                        && ((feet[0] - x as f32 - 0.5).abs() >= clear
                            || (feet[2] - z as f32 - 0.5).abs() >= clear);
                    if blocks_body(found) && !beside_post {
                        return true;
                    }
                }
            }
        }
        false
    }

    #[test]
    fn the_zipline_of_the_ecole_is_caught_from_the_belvedere_and_ridden_down_to_its_gold() {
        let [top, bottom] = zipline_posts();
        // each post tops a mast of posts, standing on a block
        let mut feet_of_mast = [0; 2];
        for (index, [x, y, z]) in [top, bottom].into_iter().enumerate() {
            let mut foot = y;
            while cell(x, foot, z) == Cell::ZiplinePost {
                foot -= 1;
            }
            assert!(foot < y && supports(cell(x, foot, z)), "{index}");
            feet_of_mast[index] = foot + 1;
        }
        let tie = |[x, y, z]: [i32; 3]| [x as f32 + 0.5, y as f32 + ZIP_TIE, z as f32 + 0.5];
        let (a, b) = (tie(top), tie(bottom));
        let way = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let at = |along: f32| [0, 1, 2].map(|i| a[i] + way[i] * along / length);
        let hanging = |along: f32| {
            let hands = at(along);
            [
                hands[0],
                hands[1] - HANDS_ABOVE_HEAD - BODY_HEIGHT,
                hands[2],
            ]
        };
        let (first, last) = (ZIP_END_CLEAR, length - ZIP_END_CLEAR);

        // a player standing on the belvedere beside the top post, its feet at the foot of the
        // mast, catches the cable with a press of use: the cable is just over its head, within
        // reach of its hands, and its body hangs free there
        let [x, _, z] = top;
        // (how far the cable is from the hands, how far over the head, whether the body hangs
        // free) for each place beside the post
        let catches: Vec<(f32, f32, bool)> = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter(|(dx, dz)| standable(x + dx, feet_of_mast[0], z + dz))
            .map(|(dx, dz)| {
                let feet = [
                    (x + dx) as f32 + 0.5,
                    feet_of_mast[0] as f32,
                    (z + dz) as f32 + 0.5,
                ];
                let hands = [feet[0], feet[1] + BODY_HEIGHT + HANDS_ABOVE_HEAD, feet[2]];
                let along = ([0, 1, 2]
                    .map(|i| (hands[i] - a[i]) * way[i])
                    .iter()
                    .sum::<f32>()
                    / length)
                    .clamp(first, last);
                let cable = at(along);
                let reach = [0, 1, 2].map(|i| (cable[i] - hands[i]).powi(2));
                let reach = reach.iter().sum::<f32>().sqrt();
                let over_head = cable[1] - (feet[1] + BODY_HEIGHT);
                (reach, over_head, !body_blocked(hanging(along)))
            })
            .collect();
        let caught = catches
            .iter()
            .any(|&(reach, over_head, free)| reach <= ZIP_GRAB - 0.2 && over_head > 0.0 && free);
        assert!(caught, "not caught from the belvedere: {catches:?}");

        // a real slide, gentle
        let slope = (-way[1] / length).asin().to_degrees();
        assert!((10.0..=20.0).contains(&length), "{length}");
        assert!((10.0..=20.0).contains(&slope), "{slope}°");
        // nothing in the way of the body, from the top post to the bottom one
        let steps = ((last - first) / 0.05).ceil() as u32;
        for step in 0..=steps {
            let along = first + (last - first) * step as f32 / steps as f32;
            assert!(!body_blocked(hanging(along)), "blocked at {along}");
        }
        // stopped by the bottom post, it lets go and drops a block or two onto the station's
        // gold, on the path
        let feet = hanging(last);
        let [gx, gy, gz] = Station::Zipline.target_cell();
        let (fx, _, fz) = cell_of(feet);
        assert_eq!((fx, fz), (gx, gz));
        let drop = feet[1] - (gy + 1) as f32;
        assert!((0.5..=2.5).contains(&drop), "{drop}");
        let path = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|(dx, dz)| cell(gx + dx, gy, gz + dz) == Cell::PolishedLimestone);
        assert!(path, "the gold by the path");
    }
}
