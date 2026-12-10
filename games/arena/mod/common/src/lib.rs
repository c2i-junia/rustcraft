//! The map of The Cage and its rules, shared by its worldgen and its gameplay: a square floor
//! over the void, ringed by a low rim and the posts of a cage, with a gold zone at its centre to
//! capture; at the west and east edges the bases of Braise and Givre, each with a row of five
//! pedestals, one per kit, where the players choose theirs before each round; south of it the
//! glass gallery where the players wait and those out of the round watch.
//!
//! The rules of a round: the kits, the knock back that grows with each hit taken, the capture of
//! the centre, who won the round and the game; and the side panel. The map is symmetric across
//! the plane `x = 0.5`: the cell `(x, y, z)` mirrors `(-x, y, z)`.
//!
//! A plain library with no import of the game, tested natively.

use serde::{Deserialize, Serialize};

/// The height of the floor, the block the players stand on: the height a new player of a void
/// world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The half side of the floor: it spans `-HALF..=HALF` on both axes.
pub const HALF: i32 = 8;
/// The rim around the floor, one block high, so that a walk never falls off: only a blow that
/// lifts a player flies it over.
pub const RIM: i32 = HALF + 1;
/// The posts of the cage, on the rim, and their height over the floor.
pub const POST_EVERY: i32 = 3;
pub const POST_HEIGHT: i32 = 4;
/// The zone to capture, at the centre: `-ZONE..=ZONE` on both axes.
pub const ZONE: i32 = 1;
/// The bases: the columns `BASE_U..=HALF` from the middle toward each side, and the column of the
/// pedestals in them, at the edge.
pub const BASE_U: i32 = 6;
pub const PEDESTAL_U: i32 = HALF;
/// The column where the players of a base start a round, in front of the pedestals.
pub const START_U: i32 = 6;

/// The glass gallery, south of the floor: its floor's height, its centre on z and its half side;
/// its walls are 2 high.
pub const GALLERY_Y: i32 = FLOOR_Y + 8;
pub const GALLERY_Z: i32 = 16;
pub const GALLERY_HALF: i32 = 4;
pub const GALLERY_WALL: i32 = 2;
/// Where the players wait for the game, and those out of a round watch from: their feet, in the
/// gallery, near the world's origin.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, GALLERY_Z as f32 + 0.5];

/// Feet under this height fell off the cage: the player is out of the round.
pub const FALL_Y: f32 = (FLOOR_Y - 6) as f32;
/// The box of a player (`shared::players::PLAYER_HEIGHT`).
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The seconds of the choice of the kits before a round, of a round at most, and between two.
pub const CHOOSE_SECS: u64 = 6;
pub const ROUND_SECS: u64 = 90;
pub const BETWEEN_SECS: u64 = 4;
/// The seconds a side alone in the zone takes to capture it.
pub const CAPTURE_SECS: u64 = 8;
pub const TICKS_PER_SECOND: u64 = 20;

/// The knock back of a hit, in blocks a second (`players::launch`): away from the one who hit,
/// and up, each growing with the hits the player took this round, up to a cap.
pub const KNOCK_BASE: f32 = 4.0;
pub const KNOCK_PER_HIT: f32 = 2.0;
pub const KNOCK_MAX: f32 = 30.0;
pub const LIFT_BASE: f32 = 5.0;
pub const LIFT_PER_HIT: f32 = 0.8;
pub const LIFT_MAX: f32 = 12.0;
/// What the guard of a weapon leaves of the knock back of a blow, as of its damage.
pub const GUARDED_KNOCK: f32 = 0.5;
/// The health a blow must take to count as a hit: a burn's tick does not.
pub const HIT_DAMAGE: u32 = 2;
/// How far the one who hit may stand, to be told apart: the nearest player of another side
/// within it.
pub const HIT_REACH: f32 = 24.0;

/// The blocks of the map.
pub const FLOOR_BLOCK: &str = "polished_stone";
pub const BASE_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];
pub const ZONE_BLOCK: &str = "gold_block";
pub const RIM_BLOCK: &str = "polished_basalt";
pub const GLASS_BLOCK: &str = "glass";

/// The colour tags of the sides in the side panel, and the names of Braise and Givre.
pub const SIDE_TAGS: [&str; 2] = ["{ember}", "{frost}"];
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// The game, by its players at the start: two, a duel in the best of 7 rounds; an even count
/// from four, two teams; an odd count from three, each for itself (two teams would be unfair).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Duel,
    Teams,
    Melee,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        match players {
            0..=2 => Mode::Duel,
            n if n % 2 == 0 => Mode::Teams,
            _ => Mode::Melee,
        }
    }

    /// The rounds a side must win to take the game: 4 of a best of 7 in a duel, else 3.
    pub fn wins_needed(self) -> u32 {
        match self {
            Mode::Duel => 4,
            Mode::Teams | Mode::Melee => 3,
        }
    }

    /// The rounds played at most: past them, the most rounds won take the game.
    pub fn rounds(self) -> u32 {
        2 * self.wins_needed() - 1
    }

    /// The side of the player `index` of `players`: Braise and Givre in turn, or its own in a
    /// melee.
    pub fn side_of(self, index: usize) -> usize {
        match self {
            Mode::Duel | Mode::Teams => index % 2,
            Mode::Melee => index,
        }
    }

    /// How many sides there are for `players`.
    pub fn sides(self, players: usize) -> usize {
        match self {
            Mode::Duel | Mode::Teams => 2,
            Mode::Melee => players,
        }
    }
}

/// The base of a side: west for even sides (Braise), east for odd ones (Givre). In a melee the
/// players choose in the base of their side's parity, then start around the zone.
pub fn base_of(side: usize) -> usize {
    side % 2
}

/// The way from the centre to the base `base`, on x: -1 west, 1 east.
pub fn toward(base: usize) -> i32 {
    if base == 0 {
        -1
    } else {
        1
    }
}

/// The five kits, each chosen on its pedestal before a round. Their weapons are the arsenal of
/// crossing blades (`docs/rfcs/combat.md`): the sword's tempo, the dagger to flank, the spear
/// to hold the distance, the axe to break guards, the sword and shield to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kit {
    /// An iron sword and speed.
    Blade,
    /// A bow and arrows, a dagger.
    Bow,
    /// A spear and the frost shard, whose burst slows the players in front.
    Frost,
    /// A stone axe and the ember, whose dash throws its player ahead and burns those near.
    Ember,
    /// A shield and a stone sword, an iron chestplate worn; its blows count twice toward the
    /// knock back of the hit.
    Shield,
}

pub const KITS: [Kit; 5] = [Kit::Blade, Kit::Bow, Kit::Frost, Kit::Ember, Kit::Shield];

impl Kit {
    /// Its name in the language files (`arena.kit.<name>`, `arena.kit.<name>.hint`).
    pub fn key(self) -> &'static str {
        match self {
            Kit::Blade => "blade",
            Kit::Bow => "bow",
            Kit::Frost => "frost",
            Kit::Ember => "ember",
            Kit::Shield => "shield",
        }
    }

    /// The block of its pedestal.
    pub fn pedestal(self) -> &'static str {
        match self {
            Kit::Blade => "iron_block",
            Kit::Bow => "oak_planks",
            Kit::Frost => "ice",
            Kit::Ember => "copper_block",
            Kit::Shield => "obsidian",
        }
    }

    /// What it gives, slot by slot: the slot (`OFF_HAND_SLOT` for the off hand), the item and the
    /// count.
    pub fn items(self) -> &'static [(u8, &'static str, u32)] {
        match self {
            Kit::Blade => &[(0, "iron_sword", 1)],
            Kit::Bow => &[(0, "bow", 1), (1, "dagger", 1), (8, "arrow", 16)],
            Kit::Frost => &[(0, "spear", 1), (1, FROST_ITEM, 1)],
            Kit::Ember => &[(0, "stone_axe", 1), (1, EMBER_ITEM, 1)],
            Kit::Shield => &[(0, "stone_sword", 1), (OFF_HAND_SLOT, "shield", 1)],
        }
    }

    /// The hits a blow of this kit counts for, toward the knock back of the one it hits.
    pub fn weight(self) -> u32 {
        if self == Kit::Shield {
            2
        } else {
            1
        }
    }
}

/// The slot of the off hand for `players::set_slot` (`rustcraft_modapi::players::OFF_HAND_SLOT`,
/// which the gameplay checks it against).
pub const OFF_HAND_SLOT: u8 = 36;

/// The items of the frost and the ember: a right click uses them (`players::set_cooldown`
/// recharges them).
pub const FROST_ITEM: &str = "snowball";
pub const EMBER_ITEM: &str = "mother_ember";
/// The frost's burst: the players of another side within `FROST_REACH` in front of its player
/// (the cosine of the angle to its look at least `FROST_CONE`) are slowed, level 2, for
/// `FROST_TICKS`; it recharges in `FROST_COOLDOWN` ticks.
pub const FROST_REACH: f32 = 6.0;
pub const FROST_CONE: f32 = 0.5;
pub const FROST_TICKS: u32 = 60;
pub const FROST_COOLDOWN: u32 = 120;
/// The ember's dash: along the look, level, and up, in blocks a second; it burns the players of
/// another side within `EMBER_REACH` of its start for `EMBER_TICKS`, and recharges in
/// `EMBER_COOLDOWN` ticks.
pub const DASH: f32 = 16.0;
pub const DASH_UP: f32 = 5.0;
pub const EMBER_REACH: f32 = 3.0;
pub const EMBER_TICKS: u32 = 60;
pub const EMBER_COOLDOWN: u32 = 100;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The floor.
    Floor,
    /// The floor of the base of Braise (0) or Givre (1).
    Base(usize),
    /// A pedestal, of the kit given.
    Pedestal(Kit),
    /// The zone at the centre.
    Zone,
    /// The rim and the posts.
    Rim,
    /// The gallery.
    Glass,
}

/// The kit of the pedestal at `(u, z)` of a base, if one stands there: five along its edge, two
/// blocks apart.
pub fn pedestal_at(u: i32, z: i32) -> Option<Kit> {
    if u != PEDESTAL_U || z % 2 != 0 || z.abs() > 4 {
        return None;
    }
    Some(KITS[((z + 4) / 2) as usize])
}

/// The cell of the pedestal of `kit` in `base`.
pub fn pedestal(base: usize, kit: Kit) -> [i32; 3] {
    let index = KITS.iter().position(|&k| k == kit).unwrap() as i32;
    [PEDESTAL_U * toward(base), FLOOR_Y, index * 2 - 4]
}

/// Whether the column `(x, z)` is in the zone at the centre.
pub fn in_zone(x: i32, z: i32) -> bool {
    x.abs() <= ZONE && z.abs() <= ZONE
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let (gx, gz) = (x.abs(), (z - GALLERY_Z).abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        let wall = gx == GALLERY_HALF || gz == GALLERY_HALF;
        if y == GALLERY_Y || (wall && y > GALLERY_Y && y <= GALLERY_Y + GALLERY_WALL) {
            return Cell::Glass;
        }
    }
    let (ax, az) = (x.abs(), z.abs());
    if ax.max(az) == RIM {
        let post = (x % POST_EVERY == 0 && az == RIM) || (z % POST_EVERY == 0 && ax == RIM);
        let height = if post || (ax == RIM && az == RIM) {
            POST_HEIGHT
        } else {
            1
        };
        return if (FLOOR_Y..=FLOOR_Y + height).contains(&y) {
            Cell::Rim
        } else {
            Cell::Air
        };
    }
    if ax > HALF || az > HALF || y != FLOOR_Y {
        return Cell::Air;
    }
    if in_zone(x, z) {
        return Cell::Zone;
    }
    if ax >= BASE_U {
        let base = usize::from(x > 0);
        return match pedestal_at(ax, z) {
            Some(kit) => Cell::Pedestal(kit),
            None => Cell::Base(base),
        };
    }
    Cell::Floor
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-RIM, FLOOR_Y, -RIM],
        [RIM, GALLERY_Y + GALLERY_WALL, GALLERY_Z + GALLERY_HALF],
    )
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    let ([_, y0, _], [_, y1, _]) = region();
    (y0..=y1).rev().find(|&y| cell(x, y, z) != Cell::Air)
}

/// The kit of the pedestal under the feet `feet`, if they stand on one.
pub fn kit_under(feet: [f32; 3]) -> Option<Kit> {
    let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
    if (feet[1] - (FLOOR_Y + 1) as f32).abs() > 0.5 {
        return None;
    }
    pedestal_at(x.abs(), z)
}

/// Whether the feet `feet` stand in the zone at the centre.
pub fn feet_in_zone(feet: [f32; 3]) -> bool {
    let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
    in_zone(x, z) && (FLOOR_Y as f32 + 0.5..FLOOR_Y as f32 + 3.0).contains(&feet[1])
}

/// Whether the feet `feet` fell off the cage.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// Whether the feet `feet` are in the base `base`, where the players wait while they choose.
pub fn in_base(base: usize, feet: [f32; 3]) -> bool {
    feet[0].floor() as i32 * toward(base) >= BASE_U - 1
}

/// Where player `index` of the `count` of a base chooses its kit and starts a duel's or a team's
/// round: its feet in front of the pedestals, facing the centre (the yaw in degrees, 0 toward -z,
/// 90 toward -x).
pub fn start(base: usize, index: usize, count: usize) -> ([f32; 3], f32) {
    let count = count.clamp(1, 4) as i32;
    let index = (index % 4) as i32 % count;
    let z = index * 2 - (count - 1);
    let x = START_U * toward(base);
    let yaw = if base == 0 { 270.0 } else { 90.0 };
    ([x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5], yaw)
}

/// Where the player `index` of the `count` of a melee starts its round: on a ring around the
/// zone, facing it.
pub fn melee_start(index: usize, count: usize) -> ([f32; 3], f32) {
    let angle = std::f32::consts::TAU * index as f32 / count.max(1) as f32;
    let (sin, cos) = angle.sin_cos();
    let (x, z) = ((5.0 * cos).round() as i32, (5.0 * sin).round() as i32);
    // the yaw that looks back at the centre: a yaw looks along (-sin, -cos) on x and z
    let yaw = ((x as f32).atan2(z as f32).to_degrees() + 360.0) % 360.0;
    ([x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5], yaw)
}

/// The knock back of a hit on a player that took `hits` this round (this one counted), at `at`,
/// from one at `from`: away from it, level, and up, in blocks a second.
pub fn knock(hits: u32, at: [f32; 3], from: Option<[f32; 3]>) -> [f32; 3] {
    let n = hits as f32;
    let push = (KNOCK_BASE + KNOCK_PER_HIT * n).min(KNOCK_MAX);
    let lift = (LIFT_BASE + LIFT_PER_HIT * n).min(LIFT_MAX);
    let (dx, dz) = match from {
        Some(from) => (at[0] - from[0], at[2] - from[2]),
        None => (0.0, 0.0),
    };
    let length = (dx * dx + dz * dz).sqrt();
    if length < 1e-3 {
        return [0.0, lift, 0.0];
    }
    [dx / length * push, lift, dz / length * push]
}

/// The knock back percent shown for `hits`: 15 a hit, as a fighting game counts it.
pub fn percent(hits: u32) -> u32 {
    hits * 15
}

/// The centre's capture: the side that holds it and the ticks it held it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capture {
    pub side: Option<usize>,
    pub ticks: u64,
}

impl Capture {
    /// A tick, with the sides whose players stand in the zone: a side alone takes it (from the
    /// other's hold, which it first wears down twice as fast), several hold it as it is, and
    /// none lets it wane slowly. The side that captured it, once it is full.
    pub fn tick(&mut self, sides_in: &[usize], now: u64) -> Option<usize> {
        let mut sides: Vec<usize> = sides_in.to_vec();
        sides.sort_unstable();
        sides.dedup();
        match sides[..] {
            [side] => match self.side {
                Some(held) if held != side => {
                    self.ticks = self.ticks.saturating_sub(2);
                    if self.ticks == 0 {
                        self.side = None;
                    }
                }
                _ => {
                    self.side = Some(side);
                    self.ticks += 1;
                }
            },
            [] if now.is_multiple_of(4) => {
                self.ticks = self.ticks.saturating_sub(1);
                if self.ticks == 0 {
                    self.side = None;
                }
            }
            _ => {}
        }
        (self.ticks >= CAPTURE_SECS * TICKS_PER_SECOND)
            .then_some(self.side)
            .flatten()
    }

    /// How full it is, in percent.
    pub fn percent(&self) -> u32 {
        (self.ticks * 100 / (CAPTURE_SECS * TICKS_PER_SECOND)).min(100) as u32
    }

    /// Its bar, for the action bar: ten squares, coloured with the side that holds it.
    pub fn bar(&self, tags: &[&str]) -> String {
        let full = (self.percent() / 10) as usize;
        let tag = self.side.map_or("{grey}", |side| tags[side % tags.len()]);
        format!(
            "{tag}{}{{grey}}{} {}%",
            "■".repeat(full),
            "□".repeat(10 - full),
            self.percent()
        )
    }
}

/// How a round ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The side given won it, by standing last or capturing the centre.
    Won(usize),
    /// No one won it.
    Draw,
}

/// The round's outcome when the sides still standing are `standing` (players per side), the
/// centre `captured` by a side, or the time `up`: none while it goes on. At the time, the side
/// with more players standing wins, else the side that holds more of the centre.
pub fn outcome(
    standing: &[usize],
    captured: Option<usize>,
    up: bool,
    capture: &Capture,
) -> Option<Outcome> {
    if let Some(side) = captured {
        return Some(Outcome::Won(side));
    }
    let left: Vec<usize> = (0..standing.len()).filter(|&s| standing[s] > 0).collect();
    match left[..] {
        [] => return Some(Outcome::Draw),
        [side] => return Some(Outcome::Won(side)),
        _ => {}
    }
    if !up {
        return None;
    }
    let most = *standing.iter().max().unwrap_or(&0);
    let ahead: Vec<usize> = (0..standing.len())
        .filter(|&s| standing[s] == most)
        .collect();
    Some(match (&ahead[..], capture.side) {
        (&[side], _) => Outcome::Won(side),
        (_, Some(side)) if ahead.contains(&side) => Outcome::Won(side),
        _ => Outcome::Draw,
    })
}

/// The rounds a side must win in a short game (the option Length, Short), whatever the mode: 2
/// of a best of 3. A game of the rules Duel is always that short.
pub const SHORT_WINS: u32 = 2;

/// The round's outcome under the rules Duel, where the fighters fight to the death without the
/// knock back of the hits nor the centre: the one still standing wins it; at the time `up`, the
/// one with more health (`health`, each side's), else it is a draw.
pub fn duel_outcome(standing: &[usize], health: &[u32], up: bool) -> Option<Outcome> {
    let left: Vec<usize> = (0..standing.len()).filter(|&s| standing[s] > 0).collect();
    match left[..] {
        [] => return Some(Outcome::Draw),
        [side] => return Some(Outcome::Won(side)),
        _ => {}
    }
    if !up {
        return None;
    }
    let most = left.iter().map(|&side| health[side]).max().unwrap_or(0);
    let ahead: Vec<usize> = left
        .into_iter()
        .filter(|&side| health[side] == most)
        .collect();
    Some(match ahead[..] {
        [side] => Outcome::Won(side),
        _ => Outcome::Draw,
    })
}

/// Whether the game of `mode` is over after `played` rounds, the rounds won by each side `wins`.
pub fn decided(mode: Mode, played: u32, wins: &[u32]) -> bool {
    decided_at(mode.wins_needed(), played, wins)
}

/// Whether a game a side takes with `needed` rounds won is over after `played` rounds: a side
/// has them, or the `2 * needed - 1` rounds are all played.
pub fn decided_at(needed: u32, played: u32, wins: &[u32]) -> bool {
    played >= 2 * needed - 1 || wins.iter().any(|&won| won >= needed)
}

/// The place of each side by its rounds won, 1 for the most, ties sharing it.
pub fn placements(wins: &[u32]) -> Vec<u32> {
    wins.iter()
        .map(|&w| 1 + wins.iter().filter(|&&other| other > w).count() as u32)
        .collect()
}

/// Whether the side of place `placement` among `places` won: first, and alone.
pub fn won(placement: u32, places: &[u32]) -> bool {
    placement == 1 && places.iter().filter(|&&p| p == 1).count() == 1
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

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub side: usize,
    pub kit: Kit,
    /// The hits it took this round, and the players it put out in the game.
    pub hits: u32,
    pub outs: u32,
    /// Whether it is out of this round.
    pub down: bool,
}

/// The side panel: the round and the rounds that win (`needed`) and the score, then the players
/// with their kit, their knock back and their outs, and the viewer's side (`None` for a
/// spectator).
pub fn sidebar(
    mode: Mode,
    needed: u32,
    round: u32,
    wins: &[u32],
    names: &[String],
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![lang(
        "arena.sidebar.round",
        &[&(round + 1).to_string(), &needed.to_string()],
    )];
    match mode {
        Mode::Duel | Mode::Teams => lines.push(format!(
            "{{ember}}{} {}{{/}} - {{frost}}{} {}",
            SIDE_NAMES[0], wins[0], wins[1], SIDE_NAMES[1]
        )),
        Mode::Melee => {
            // the three ahead
            let mut order: Vec<usize> = (0..wins.len().min(names.len())).collect();
            order.sort_by_key(|&side| std::cmp::Reverse(wins[side]));
            let score: Vec<String> = order
                .iter()
                .take(3)
                .map(|&side| {
                    let name: String = names[side].chars().take(8).collect();
                    format!("{name} {}", wins[side])
                })
                .collect();
            lines.push(score.join(", "));
        }
    }
    lines.push(String::new());
    // the columns, aligned by each client once translated: the widths are those of the
    // header and of the row in the lang files (`{1:<10}`)
    lines.push(lang("arena.sidebar.header", &[]));
    for row in rows.iter().take(8) {
        let name: String = row.name.chars().take(9).collect();
        let tag = if row.down {
            "{grey}"
        } else {
            SIDE_TAGS[row.side % 2]
        };
        lines.push(lang(
            "arena.sidebar.row",
            &[
                tag,
                &name,
                &format!("arena.kit.{}", row.kit.key()),
                &percent(row.hits).to_string(),
                &row.outs.to_string(),
            ],
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => lang(
            "arena.sidebar.your_kit",
            &[&format!("arena.kit.{}", rows[index].kit.key())],
        ),
        None => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_floor_over_the_void_ringed_by_a_cage_with_a_zone_and_two_bases() {
        assert_eq!(cell(0, FLOOR_Y, 0), Cell::Zone);
        assert_eq!(cell(1, FLOOR_Y, -1), Cell::Zone);
        assert_eq!(cell(2, FLOOR_Y, 0), Cell::Floor);
        assert_eq!(cell(-7, FLOOR_Y, 1), Cell::Base(0));
        assert_eq!(cell(7, FLOOR_Y, 1), Cell::Base(1));
        assert_eq!(cell(HALF, FLOOR_Y, 0), Cell::Pedestal(Kit::Frost));
        assert_eq!(cell(-HALF, FLOOR_Y, -4), Cell::Pedestal(Kit::Blade));
        assert_eq!(cell(-HALF, FLOOR_Y, 4), Cell::Pedestal(Kit::Shield));
        assert_eq!(cell(0, FLOOR_Y + 1, 0), Cell::Air);
        assert_eq!(cell(0, FLOOR_Y - 1, 0), Cell::Air, "the void");
        // a rim one high all around, posts higher, the corners too
        assert_eq!(cell(RIM, FLOOR_Y + 1, 1), Cell::Rim);
        assert_eq!(cell(RIM, FLOOR_Y + 2, 1), Cell::Air);
        assert_eq!(cell(RIM, FLOOR_Y + POST_HEIGHT, 3), Cell::Rim);
        assert_eq!(cell(RIM, FLOOR_Y + POST_HEIGHT, RIM), Cell::Rim);
        assert_eq!(cell(RIM + 1, FLOOR_Y, 0), Cell::Air);
        // each kit has one pedestal in each base, at its edge
        for base in 0..2 {
            for kit in KITS {
                let [x, y, z] = pedestal(base, kit);
                assert_eq!(cell(x, y, z), Cell::Pedestal(kit));
                let feet = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
                assert_eq!(kit_under(feet), Some(kit));
                assert!(in_base(base, feet));
            }
        }
        assert_eq!(kit_under([0.5, 65.0, 0.5]), None);
        // the map mirrors itself
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 2..=x1 + 2 {
            for y in y0 - 2..=y1 + 2 {
                for z in z0 - 2..=z1 + 2 {
                    let mirrored = match cell(-x, y, z) {
                        Cell::Base(side) => Cell::Base(1 - side),
                        other => other,
                    };
                    assert_eq!(cell(x, y, z), mirrored, "({x}, {y}, {z})");
                }
            }
        }
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(cell(x as i32, y as i32, z as i32), Cell::Air);
        assert!(GALLERY_Z - GALLERY_HALF > RIM + 2, "apart from the cage");
    }

    #[test]
    fn the_map_fits_its_region() {
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 3..=x1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                for y in y0 - 3..=y1 + 3 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
        assert_eq!(surface(0, 0), Some(FLOOR_Y));
        assert_eq!(surface(RIM, 0), Some(FLOOR_Y + POST_HEIGHT));
        assert_eq!(surface(RIM, 1), Some(FLOOR_Y + 1));
        assert_eq!(surface(0, GALLERY_Z), Some(GALLERY_Y));
        assert_eq!(surface(RIM + 1, 0), None);
    }

    #[test]
    fn the_players_start_in_their_base_or_around_the_zone() {
        for count in 1..=4 {
            for base in 0..2 {
                let mut places = Vec::new();
                for index in 0..count {
                    let (feet, yaw) = start(base, index, count);
                    let [x, y, z] = feet.map(|c| c.floor() as i32);
                    assert_eq!(cell(x, y - 1, z), Cell::Base(base));
                    assert!(in_base(base, feet));
                    assert!(!in_base(1 - base, feet));
                    assert_eq!(kit_under(feet), None, "in front of the pedestals");
                    assert_eq!(yaw, if base == 0 { 270.0 } else { 90.0 });
                    places.push((x, z));
                }
                places.dedup();
                assert_eq!(places.len(), count);
            }
        }
        for count in [3, 5, 7] {
            let mut places = Vec::new();
            for index in 0..count {
                let (feet, _) = melee_start(index, count);
                let [x, y, z] = feet.map(|c| c.floor() as i32);
                assert!(matches!(cell(x, y - 1, z), Cell::Floor | Cell::Base(_)));
                assert!(!in_zone(x, z));
                places.push((x, z));
            }
            places.sort();
            places.dedup();
            assert_eq!(places.len(), count, "each its place");
        }
        // the one of a melee in the east looks west, toward the centre
        let (_, yaw) = melee_start(0, 3);
        assert!((yaw - 90.0).abs() < 1.0, "{yaw}");
        // and the one of the south looks north
        let (feet, yaw) = melee_start(1, 4);
        assert_eq!(feet[2], 5.5);
        assert!(yaw.abs() < 1.0, "{yaw}");
    }

    #[test]
    fn the_knock_back_grows_with_each_hit_up_to_a_cap() {
        let at = [3.5, 65.0, 0.5];
        let from = Some([1.5, 65.0, 0.5]);
        let mut last = 0.0;
        for hits in 1..=8 {
            let [x, up, z] = knock(hits, at, from);
            assert!(x > last, "{hits}: {x}");
            assert!(z.abs() < 1e-4 && up > 0.0);
            last = x;
        }
        // a few hits do not lift over the rim; many do
        let lift = |hits| knock(hits, at, from)[1];
        let height = |v: f32| v * v / (2.0 * 32.0);
        assert!(height(lift(1)) < 1.0, "{}", lift(1));
        assert!(height(lift(6)) > 1.0, "{}", lift(6));
        assert_eq!(knock(50, at, from)[0], KNOCK_MAX);
        assert_eq!(knock(50, at, from)[1], LIFT_MAX);
        // with no one near, straight up
        assert_eq!(knock(1, at, None), [0.0, LIFT_BASE + LIFT_PER_HIT, 0.0]);
        assert_eq!(percent(3), 45);
        assert_eq!(Kit::Shield.weight(), 2);
        assert_eq!(Kit::Bow.weight(), 1);
    }

    #[test]
    fn a_side_alone_in_the_zone_captures_it() {
        let full = CAPTURE_SECS * TICKS_PER_SECOND;
        let mut capture = Capture::default();
        for now in 0..full - 1 {
            assert_eq!(capture.tick(&[0], now), None);
        }
        assert_eq!(capture.percent(), 99);
        assert!(capture
            .bar(&SIDE_TAGS)
            .starts_with("{ember}■■■■■■■■■{grey}□ 99%"));
        // contested: it holds
        capture.tick(&[0, 1], 0);
        assert_eq!(capture.ticks, full - 1);
        // the other side alone wears it down twice as fast, then takes it
        for now in 0..(full - 1).div_ceil(2) {
            capture.tick(&[1], now);
        }
        assert_eq!(capture.side, None);
        capture.tick(&[1, 1], 1);
        assert_eq!(capture.side, Some(1));
        // empty, it wanes slowly
        capture.tick(&[], 4);
        assert_eq!(capture.side, None);
        let mut capture = Capture::default();
        let mut taken = None;
        for now in 0..full {
            taken = capture.tick(&[1], now);
        }
        assert_eq!(taken, Some(1));
        assert!(feet_in_zone([0.5, 65.0, 0.5]));
        assert!(feet_in_zone([-0.9, 65.4, 1.9]));
        assert!(!feet_in_zone([2.5, 65.0, 0.5]));
        assert!(!feet_in_zone([0.5, 70.0, 0.5]), "over it");
    }

    #[test]
    fn rounds_and_games_are_won_as_their_modes_say() {
        let none = Capture::default();
        assert_eq!(outcome(&[1, 1], None, false, &none), None);
        assert_eq!(outcome(&[1, 0], None, false, &none), Some(Outcome::Won(0)));
        assert_eq!(outcome(&[0, 0], None, false, &none), Some(Outcome::Draw));
        assert_eq!(
            outcome(&[2, 2], Some(1), false, &none),
            Some(Outcome::Won(1))
        );
        assert_eq!(outcome(&[2, 1], None, true, &none), Some(Outcome::Won(0)));
        assert_eq!(outcome(&[1, 1], None, true, &none), Some(Outcome::Draw));
        let held = Capture {
            side: Some(1),
            ticks: 30,
        };
        assert_eq!(outcome(&[1, 1], None, true, &held), Some(Outcome::Won(1)));
        assert_eq!(outcome(&[0, 1, 1], None, false, &none), None, "a melee");
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(4), Mode::Teams);
        assert_eq!(Mode::of(8), Mode::Teams);
        assert_eq!(Mode::of(3), Mode::Melee);
        assert_eq!(Mode::of(7), Mode::Melee);
        assert_eq!(Mode::Duel.rounds(), 7);
        assert!(!decided(Mode::Duel, 6, &[3, 3]));
        assert!(decided(Mode::Duel, 4, &[4, 0]));
        assert!(
            decided(Mode::Duel, 7, &[3, 3]),
            "draws: seven rounds at most"
        );
        assert!(decided(Mode::Melee, 3, &[3, 0, 0]));
        // a short game: 2 rounds won, or 3 played
        assert!(!decided_at(SHORT_WINS, 2, &[1, 1]));
        assert!(decided_at(SHORT_WINS, 2, &[2, 0]));
        assert!(decided_at(SHORT_WINS, 3, &[1, 1]));
        assert_eq!(placements(&[4, 2]), [1, 2]);
        assert_eq!(placements(&[1, 3, 1]), [2, 1, 2]);
        assert!(won(1, &placements(&[4, 2])));
        assert!(!won(1, &placements(&[3, 3])));
        assert_eq!(Mode::Melee.side_of(4), 4);
        assert_eq!(Mode::Teams.side_of(3), 1);
    }

    #[test]
    fn a_duel_round_goes_to_the_last_standing_else_to_more_health_at_the_time() {
        assert_eq!(duel_outcome(&[1, 1], &[20, 4], false), None);
        assert_eq!(
            duel_outcome(&[1, 0], &[3, 20], false),
            Some(Outcome::Won(0))
        );
        assert_eq!(duel_outcome(&[0, 0], &[0, 0], false), Some(Outcome::Draw));
        assert_eq!(duel_outcome(&[1, 1], &[7, 12], true), Some(Outcome::Won(1)));
        assert_eq!(duel_outcome(&[1, 1], &[9, 9], true), Some(Outcome::Draw));
    }

    #[test]
    fn the_kits_hold_the_weapons_of_crossing_blades() {
        let weapon = |kit: Kit| {
            kit.items()
                .iter()
                .find(|(slot, ..)| *slot <= 1)
                .map(|i| i.1)
        };
        assert_eq!(weapon(Kit::Blade), Some("iron_sword"));
        assert_eq!(Kit::Bow.items()[1].1, "dagger");
        assert_eq!(weapon(Kit::Frost), Some("spear"));
        assert_eq!(weapon(Kit::Ember), Some("stone_axe"));
        assert_eq!(weapon(Kit::Shield), Some("stone_sword"));
        // the shield is raised from a hand only: in the off one, beside the sword
        assert!(Kit::Shield.items().contains(&(OFF_HAND_SLOT, "shield", 1)));
    }

    #[test]
    fn the_side_panel_shows_the_score_the_kits_and_the_knock() {
        let row = |name: &str, side, kit, hits, outs, down| Row {
            name: name.into(),
            side,
            kit,
            hits,
            outs,
            down,
        };
        let rows = [
            row("Ann", 0, Kit::Frost, 3, 1, false),
            row("Bob", 1, Kit::Shield, 0, 0, true),
        ];
        let lines = sidebar(Mode::Duel, 4, 2, &[2, 0], &[], &rows, Some(0));
        assert_eq!(
            lines,
            [
                lang("arena.sidebar.round", &["3", "4"]),
                "{ember}Braise 2{/} - {frost}0 Givre".to_string(),
                String::new(),
                lang("arena.sidebar.header", &[]),
                lang(
                    "arena.sidebar.row",
                    &["{ember}", "Ann", "arena.kit.frost", "45", "1"]
                ),
                lang(
                    "arena.sidebar.row",
                    &["{grey}", "Bob", "arena.kit.shield", "0", "0"]
                ),
                String::new(),
                lang("arena.sidebar.your_kit", &["arena.kit.frost"]),
            ]
        );
        let names: Vec<String> = (0..7).map(|i| format!("player_{i}")).collect();
        let many: Vec<Row> = (0..7)
            .map(|i| row(&format!("a_long_name_{i}"), i, Kit::Blade, 20, 9, false))
            .collect();
        let lines = sidebar(Mode::Melee, 3, 0, &[1; 7], &names, &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        for line in lines.iter().filter(|line| !line.starts_with('\u{1F}')) {
            let tags: usize = ["{ember}", "{frost}", "{grey}", "{/}"]
                .iter()
                .map(|tag| line.matches(tag).count() * tag.len())
                .sum();
            assert!(line.chars().count() - tags <= 40, "{line}");
        }
    }
}
