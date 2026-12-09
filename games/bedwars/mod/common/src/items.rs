//! The wares of Hypixel's Bed Wars added to the shop after the first ones, and what they call:
//! the Dream Defender (a guardian of the base for a few minutes), the bed bug (a biting bug
//! where it lands), the magic milk (the enemy traps spare its drinker a while), the compact
//! tower (narrower and taller than the instant one, with a ladder) and the team's Dragon Buff
//! (one more dragon at the sudden death); the dragons of the sudden death, which fly over the
//! map, go at the players and break the blocks the players placed along their way; and the
//! quick buy each player may edit for the round.
//!
//! What each mob does is decided here ([`defender_order`], [`bug_order`], [`dragon_order`]),
//! from where it is and where the players of the other teams are; the gameplay's `think`
//! carries it out. Pure, tested natively.

use serde::{Deserialize, Serialize};

use crate::{
    Holding, Offer, Resource, Tab, TowerCell, Ware, FEET_Y, QUICK, SURFACE_Y, TICKS_PER_SECOND,
    WARES,
};

/// The items of the wares (`assets/content/rustcraft/minigames.ron`), whose right clicks the
/// gameplay takes.
pub const DREAM_DEFENDER: &str = "dream_defender";
pub const BED_BUG: &str = "bed_bug";
pub const MAGIC_MILK: &str = "magic_milk";
pub const COMPACT_TOWER: &str = "compact_tower";

/// The kinds of mobs they call, and the dragons' (`assets/content/rustcraft/minigames.ron`): kinds
/// of a pack, which do only what the gameplay tells them.
pub const DEFENDER_KIND: &str = "bedwars_defender";
pub const BUG_KIND: &str = "bedwars_bed_bug";
pub const DRAGON_KIND: &str = "bedwars_dragon";

/// The Dream Defender: called at its team's base only, it stays `DEFENDER_SECS`, at most
/// `DEFENDERS_PER_TEAM` at once. It goes at the nearest enemy within `DEFENDER_GUARD` of the
/// base's spawn (its home) and `DEFENDER_SIGHT` of itself, and walks back home when there is none
/// or once it went `DEFENDER_LEASH` from it: it holds the base, it does not raid.
pub const DEFENDER_SECS: u64 = 240;
pub const DEFENDERS_PER_TEAM: usize = 2;
pub const DEFENDER_GUARD: f32 = 16.0;
pub const DEFENDER_SIGHT: f32 = 20.0;
pub const DEFENDER_LEASH: f32 = 20.0;
/// How near its home it stands still.
const HOME_NEAR: f32 = 2.0;

/// The bed bug: thrown in an arc as the rift pearl, at `BUG_SPEED` blocks a tick, it brings a bug
/// out where it lands, which lives `BUG_SECS` and goes at the nearest enemy within `BUG_SIGHT`.
pub const BUG_SPEED: f32 = 1.2;
pub const BUG_GRAVITY: f32 = 0.03;
pub const BUG_FLIGHT_TICKS: u32 = 100;
pub const BUG_SECS: u64 = 15;
pub const BUG_SIGHT: f32 = 14.0;

/// The magic milk: for `MILK_SECS` after it is drunk, no enemy trap springs on its drinker.
pub const MILK_SECS: u64 = 30;
pub const MILK_TICKS: u64 = MILK_SECS * TICKS_PER_SECOND;

/// The dragons of the sudden death: each goes at the nearest player of another team within
/// `DRAGON_SIGHT`, else flies its round over the map, `DRAGON_CRUISE` from the middle and
/// `DRAGON_ALTITUDE` over the islands; it breaks the blocks the players placed within
/// `DRAGON_BREAK_RADIUS` of the middle of its body, at most `DRAGON_BREAKS` a step.
pub const DRAGON_SIGHT: f32 = 48.0;
pub const DRAGON_CRUISE: f32 = 30.0;
pub const DRAGON_ALTITUDE: f32 = 12.0;
pub const DRAGON_BREAK_RADIUS: f32 = 2.5;
pub const DRAGON_BREAKS: usize = 24;
/// How high over its team's spawn a dragon appears.
pub const DRAGON_SPAWN_HEIGHT: f32 = 12.0;
/// The points of a dragon's round, and how near one it goes on to the next.
const CRUISE_POINTS: u8 = 8;
const CRUISE_NEAR: f32 = 4.0;
/// The steps (of `think`, 5 a second) a dragon that does not move goes its round before it goes
/// at a player again: its way to the player was a block of the map.
pub const DRAGON_STUCK_STEPS: u8 = 10;
pub const DRAGON_DETOUR_STEPS: u8 = 15;

/// The diamonds of the Dragon Buff: one more dragon of the team at the sudden death.
pub const DRAGON_BUFF_COST: u32 = 5;

/// The compact tower: a pillar under its user `COMPACT_HEIGHT - 1` high, which lifts it as it
/// rises, walled on three sides to the knee at its top with a merlon in front, and a ladder
/// behind it, backed by a wall, to climb back onto the perch.
pub const COMPACT_HEIGHT: i32 = 7;

/// What a mob is to do, as the gameplay tells the engine (`Intent`): a point is where the middle
/// of its body goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Order {
    Stand,
    Wander,
    WalkTo([f32; 3]),
    FlyTo([f32; 3]),
    Attack(u64),
}

/// A player a mob may go at: its id, its team, the middle of its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foe {
    pub player: u64,
    pub team: usize,
    pub at: [f32; 3],
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// On the horizontal plane.
fn far_flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The nearest to `at` of the players of a team other than `team` that `fits` lets through.
pub fn nearest_foe(
    at: [f32; 3],
    team: usize,
    foes: &[Foe],
    fits: impl Fn(&Foe) -> bool,
) -> Option<Foe> {
    foes.iter()
        .filter(|foe| foe.team != team && fits(foe))
        .min_by(|a, b| far(a.at, at).total_cmp(&far(b.at, at)))
        .copied()
}

/// A Dream Defender of `team` at `at`, its home `home` (the middle of its body standing on its
/// team's spawn): the nearest enemy within its guard and sight, else back home.
pub fn defender_order(at: [f32; 3], home: [f32; 3], team: usize, foes: &[Foe]) -> Order {
    let away = far_flat(at, home);
    if away > DEFENDER_LEASH {
        return Order::WalkTo(home);
    }
    let foe = nearest_foe(at, team, foes, |foe| {
        far(foe.at, home) <= DEFENDER_GUARD && far(foe.at, at) <= DEFENDER_SIGHT
    });
    match foe {
        Some(foe) => Order::Attack(foe.player),
        None if away > HOME_NEAR => Order::WalkTo(home),
        None => Order::Stand,
    }
}

/// A bed bug of `team` at `at`: the nearest enemy in sight, else it wanders.
pub fn bug_order(at: [f32; 3], team: usize, foes: &[Foe]) -> Order {
    match nearest_foe(at, team, foes, |foe| far(foe.at, at) <= BUG_SIGHT) {
        Some(foe) => Order::Attack(foe.player),
        None => Order::Wander,
    }
}

/// The point `k` of the dragons' round over the map: a ring about the middle.
pub fn cruise_point(k: u8) -> [f32; 3] {
    let angle = f32::from(k % CRUISE_POINTS) * std::f32::consts::TAU / f32::from(CRUISE_POINTS);
    [
        0.5 + DRAGON_CRUISE * angle.cos(),
        FEET_Y + DRAGON_ALTITUDE,
        0.5 + DRAGON_CRUISE * angle.sin(),
    ]
}

/// What a dragon remembers between two steps: the point of its round it flies to, where it was,
/// how long it has not moved going at a player, and the steps left of a detour by its round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flyer {
    pub waypoint: u8,
    pub last: [f32; 3],
    pub stuck: u8,
    pub detour: u8,
}

/// A dragon of `team` at `at`: the nearest player of another team in sight, but while a block of
/// the map held it up on its way (it goes its round a while); else its round.
pub fn dragon_order(at: [f32; 3], team: usize, foes: &[Foe], flyer: &mut Flyer) -> Order {
    let moved = far(at, flyer.last) > 0.3;
    flyer.last = at;
    let foe = nearest_foe(at, team, foes, |foe| far(foe.at, at) <= DRAGON_SIGHT);
    if flyer.detour > 0 {
        flyer.detour -= 1;
    } else if let Some(foe) = foe {
        // held up against the map on its way: a detour by its round
        flyer.stuck = if moved || far(foe.at, at) <= 3.0 {
            0
        } else {
            flyer.stuck + 1
        };
        if flyer.stuck < DRAGON_STUCK_STEPS {
            return Order::Attack(foe.player);
        }
        flyer.stuck = 0;
        flyer.detour = DRAGON_DETOUR_STEPS;
        flyer.waypoint = flyer.waypoint.wrapping_add(1);
    }
    let mut point = cruise_point(flyer.waypoint);
    if far(at, point) < CRUISE_NEAR {
        flyer.waypoint = flyer.waypoint.wrapping_add(1) % CRUISE_POINTS;
        point = cruise_point(flyer.waypoint);
    }
    Order::FlyTo(point)
}

/// Of the cells `placed` (the blocks the players placed), those a dragon at `at` (the middle of
/// its body) breaks: within `DRAGON_BREAK_RADIUS`, the nearest first, `DRAGON_BREAKS` at most.
pub fn dragon_breaks<'a>(
    at: [f32; 3],
    placed: impl Iterator<Item = &'a [i32; 3]>,
) -> Vec<[i32; 3]> {
    let reach = DRAGON_BREAK_RADIUS.ceil() as i32;
    let centre = at.map(|v| v.floor() as i32);
    let mut cells: Vec<([i32; 3], f32)> = placed
        .filter(|cell| (0..3).all(|i| (cell[i] - centre[i]).abs() <= reach))
        .map(|&cell| (cell, far(cell.map(|v| v as f32 + 0.5), at)))
        .filter(|&(_, d)| d <= DRAGON_BREAK_RADIUS)
        .collect();
    cells.sort_by(|a, b| a.1.total_cmp(&b.1));
    cells
        .into_iter()
        .take(DRAGON_BREAKS)
        .map(|(cell, _)| cell)
        .collect()
}

/// The dragons of the sudden death: one for each team still standing (`standing[t]`), and one
/// more for a team with the Dragon Buff (`buffs[t]`); the team of each.
pub fn dragons(standing: &[bool], buffs: &[bool]) -> Vec<usize> {
    let mut teams = Vec::new();
    for (t, &up) in standing.iter().enumerate() {
        if up {
            teams.push(t);
            if buffs.get(t).copied().unwrap_or(false) {
                teams.push(t);
            }
        }
    }
    teams
}

/// The step from the pillar of a compact tower raised looking along `look` to its ladder, and
/// from its ladder to the wall it leans on: behind its user, along the main axis of the look.
pub fn compact_tower_back(look: [f32; 2]) -> [i32; 2] {
    if look[0].abs() >= look[1].abs() {
        [-look[0].signum() as i32, 0]
    } else {
        [0, -look[1].signum() as i32]
    }
}

/// The cells of a compact tower raised by feet at `feet` looking along `look` (its horizontal
/// part), level by level: its walls, the ladder and the wall behind it, then the pillar's cell
/// (but at the top), which lifts its user. The ladder's cells apart: the others are wool.
pub fn compact_tower_cells(feet: [f32; 3], look: [f32; 2]) -> (Vec<TowerCell>, Vec<[i32; 3]>) {
    let [x, y, z] = feet.map(|v| v.floor() as i32);
    // the look along its main axis: the front; the ladder is behind
    let [bx, bz] = compact_tower_back(look);
    let front = [-bx, -bz];
    let side = [front[1], -front[0]];
    let at = |[da, db]: [i32; 2], level: i32| [x + da, y + level, z + db];
    let neg = |[a, b]: [i32; 2]| [-a, -b];
    let back = neg(front);
    let behind = [2 * back[0], 2 * back[1]];
    let mut cells = Vec::new();
    let mut ladders = Vec::new();
    for level in 0..=COMPACT_HEIGHT {
        let top = level == COMPACT_HEIGHT;
        let walls: &[[i32; 2]] = if top {
            &[[0, 0]]
        } else {
            &[[1, 0], [0, 1], [0, -1]]
        };
        for &[f, s] in walls {
            // `[1, 0]` is the front, `[0, ±1]` the sides; `[0, 0]` the merlon over the front
            let offset = if top {
                front
            } else {
                [f * front[0] + s * side[0], f * front[1] + s * side[1]]
            };
            cells.push(TowerCell {
                at: at(offset, level),
                lift: false,
            });
        }
        if !top {
            cells.push(TowerCell {
                at: at(behind, level),
                lift: false,
            });
            let ladder = at(back, level);
            cells.push(TowerCell {
                at: ladder,
                lift: false,
            });
            ladders.push(ladder);
        }
        if level < COMPACT_HEIGHT - 1 {
            cells.push(TowerCell {
                at: at([0, 0], level),
                lift: true,
            });
        }
    }
    (cells, ladders)
}

/// Whether the ware may sit in the quick buy: not a team upgrade, bought elsewhere.
pub fn quickable(ware: Ware) -> bool {
    ware.tab() != Tab::Upgrades
}

/// The ware a player names in `/qb`: by its id or by its name (`fireball`, `dream_defender`).
pub fn parse_ware(arg: &str) -> Option<Ware> {
    if let Ok(id) = arg.parse() {
        return Ware::of(id);
    }
    let name = arg.to_ascii_lowercase();
    WARES
        .iter()
        .copied()
        .find(|ware| ware.key().strip_prefix("bedwars.ware.") == Some(name.as_str()))
}

/// A player's quick buy: the default one (`QUICK`) until it changes a slot.
pub type Quick = [Ware; QUICK.len()];

/// The ids of the cards the quick buy adds to the shop, past those of the wares: the card that
/// starts and ends the editing, then a card for each slot while it is edited.
pub const EDIT_CARD: u32 = 1000;
pub const SLOT_CARDS: u32 = 1001;

/// A click in the shop: a ware, the card of the editing, or a slot of the quick buy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Ware(Ware),
    Edit,
    Slot(usize),
}

impl Click {
    pub fn of(id: u32) -> Option<Click> {
        match id {
            EDIT_CARD => Some(Click::Edit),
            id if (SLOT_CARDS..SLOT_CARDS + QUICK.len() as u32).contains(&id) => {
                Some(Click::Slot((id - SLOT_CARDS) as usize))
            }
            id => Ware::of(id).map(Click::Ware),
        }
    }
}

/// The offers of the wares of this module, to a buyer holding `holding`; `plain` makes an offer
/// with no line under it.
pub(crate) fn offer(
    ware: Ware,
    holding: &Holding,
    plain: impl Fn(&'static str, u32, (Resource, u32)) -> Offer,
) -> Offer {
    use Resource::*;
    let noted = |goods, count, cost, note| Offer {
        note: (note, String::new()),
        ..plain(goods, count, cost)
    };
    match ware {
        Ware::DreamDefender => noted(DREAM_DEFENDER, 1, (Iron, 120), "bedwars.note.defender"),
        Ware::BedBug => noted(BED_BUG, 1, (Iron, 24), "bedwars.note.bed_bug"),
        Ware::MagicMilk => noted(MAGIC_MILK, 1, (Gold, 4), "bedwars.note.milk"),
        Ware::CompactTower => noted(COMPACT_TOWER, 1, (Iron, 24), "bedwars.note.compact_tower"),
        _ => {
            let owned = holding.upgrades.dragon_buff;
            Offer {
                note: if owned {
                    ("bedwars.note.owned", String::new())
                } else {
                    ("bedwars.note.dragon_buff", String::new())
                },
                enabled: !owned,
                ..plain("ember_mother_spawn_egg", 1, (Diamond, DRAGON_BUFF_COST))
            }
        }
    }
}

/// The middle of the body of a mob of `height` standing with its feet at `feet`.
pub fn body(feet: [f32; 3], height: f32) -> [f32; 3] {
    [feet[0], feet[1] + height / 2.0, feet[2]]
}

/// The height of a Dream Defender (`minigames.ron`), for the middle of its body at home.
pub const DEFENDER_HEIGHT: f32 = 2.7;

/// Whether `at` is within the map's box over the void, where a mob of the round may be: under
/// it, a mob fell.
pub fn fallen(at: [f32; 3]) -> bool {
    at[1] < (SURFACE_Y - 20) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Upgrades, MAPS};

    fn foe(player: u64, team: usize, at: [f32; 3]) -> Foe {
        Foe { player, team, at }
    }

    #[test]
    fn a_defender_goes_at_the_nearest_enemy_near_its_base_never_a_teammate() {
        let home = [0.0, 66.0, 0.0];
        let foes = [
            foe(1, 0, [1.0, 66.0, 0.0]),
            foe(2, 1, [6.0, 66.0, 0.0]),
            foe(3, 2, [4.0, 66.0, 0.0]),
        ];
        // its teammate is nearest; the nearest enemy is 3
        assert_eq!(defender_order(home, home, 0, &foes), Order::Attack(3));
        // an enemy far from its base is not its business: it goes home
        let far_away = [foe(2, 1, [30.0, 66.0, 0.0])];
        let at = [5.0, 66.0, 0.0];
        assert_eq!(defender_order(at, home, 0, &far_away), Order::WalkTo(home));
        assert_eq!(defender_order(home, home, 0, &far_away), Order::Stand);
        // led away past its leash, it comes back even with an enemy at hand
        let led = [25.0, 66.0, 0.0];
        let near_it = [foe(2, 1, [14.0, 66.0, 0.0])];
        assert_eq!(defender_order(led, home, 0, &near_it), Order::WalkTo(home));
        // alone with its team, it guards
        assert_eq!(defender_order(home, home, 0, &foes[..1]), Order::Stand);
    }

    #[test]
    fn a_bed_bug_bites_the_nearest_enemy_in_sight_else_wanders() {
        let at = [0.0, 66.0, 0.0];
        let foes = [foe(1, 1, [0.5, 66.0, 0.0]), foe(2, 0, [3.0, 66.0, 0.0])];
        assert_eq!(bug_order(at, 1, &foes), Order::Attack(2));
        assert_eq!(bug_order(at, 0, &foes), Order::Attack(1));
        let far_away = [foe(2, 0, [30.0, 66.0, 0.0])];
        assert_eq!(bug_order(at, 1, &far_away), Order::Wander);
    }

    #[test]
    fn a_dragon_goes_at_the_players_of_the_other_teams_else_flies_its_round() {
        let mut flyer = Flyer::default();
        let at = [0.0, 80.0, 0.0];
        let foes = [foe(1, 0, [2.0, 66.0, 0.0]), foe(2, 1, [10.0, 66.0, 0.0])];
        assert_eq!(dragon_order(at, 0, &foes, &mut flyer), Order::Attack(2));
        // none in sight: its round, a ring over the islands about the middle
        let Order::FlyTo(point) = dragon_order(at, 0, &foes[..1], &mut flyer) else {
            panic!("its round");
        };
        assert_eq!(point[1], FEET_Y + DRAGON_ALTITUDE);
        assert!((far_flat(point, [0.5, 0.0, 0.5]) - DRAGON_CRUISE).abs() < 0.01);
        // there, it goes on to the next point
        let k = flyer.waypoint;
        let _ = dragon_order(point, 0, &foes[..1], &mut flyer);
        assert_eq!(flyer.waypoint, (k + 1) % CRUISE_POINTS);
        // held up on its way to a player, it goes its round a while, then at them again
        let mut flyer = Flyer::default();
        let held = [0.0, 70.0, 20.0];
        let mut orders = Vec::new();
        for _ in 0..DRAGON_STUCK_STEPS + DRAGON_DETOUR_STEPS + 2 {
            orders.push(dragon_order(held, 0, &foes, &mut flyer));
        }
        assert!(orders[..DRAGON_STUCK_STEPS as usize]
            .iter()
            .all(|o| *o == Order::Attack(2)));
        assert!(matches!(
            orders[DRAGON_STUCK_STEPS as usize],
            Order::FlyTo(_)
        ));
        assert_eq!(*orders.last().unwrap(), Order::Attack(2));
    }

    #[test]
    fn a_dragon_breaks_the_placed_blocks_near_it_only() {
        let placed = [[0, 64, 0], [1, 64, 0], [2, 64, 0], [5, 64, 0], [0, 70, 0]];
        let broken = dragon_breaks([0.5, 64.5, 0.5], placed.iter());
        assert_eq!(broken, vec![[0, 64, 0], [1, 64, 0], [2, 64, 0]]);
        let many: Vec<[i32; 3]> = (-3..=3)
            .flat_map(|x| (-3..=3).flat_map(move |z| (62..=67).map(move |y| [x, y, z])))
            .collect();
        assert_eq!(
            dragon_breaks([0.5, 64.5, 0.5], many.iter()).len(),
            DRAGON_BREAKS
        );
    }

    #[test]
    fn each_team_standing_has_a_dragon_and_one_more_with_the_buff() {
        assert_eq!(
            dragons(&[true, false, true, true], &[false, true, true, false]),
            [0, 2, 2, 3]
        );
        assert!(dragons(&[false, false], &[true, true]).is_empty());
    }

    #[test]
    fn the_compact_tower_is_narrow_and_tall_with_a_ladder_behind() {
        let feet = [0.5, 65.0, 0.5];
        // looking toward +x: the ladder at -x, backed at -2x
        let (cells, ladders) = compact_tower_cells(feet, [1.0, 0.2]);
        let columns: std::collections::BTreeSet<[i32; 2]> =
            cells.iter().map(|c| [c.at[0], c.at[2]]).collect();
        assert_eq!(
            columns.into_iter().collect::<Vec<_>>(),
            [[-2, 0], [-1, 0], [0, -1], [0, 0], [0, 1], [1, 0]],
            "a cross and the wall behind the ladder: narrower than the instant tower's nine"
        );
        assert_eq!(ladders.len(), COMPACT_HEIGHT as usize);
        assert!(ladders.iter().all(|l| [l[0], l[2]] == [-1, 0]));
        // the pillar lifts its user `COMPACT_HEIGHT - 1` up, higher than the instant tower's
        let lifts: Vec<i32> = cells.iter().filter(|c| c.lift).map(|c| c.at[1]).collect();
        assert_eq!(lifts, (65..65 + COMPACT_HEIGHT - 1).collect::<Vec<_>>());
        assert!(COMPACT_HEIGHT - 1 > crate::TOWER_HEIGHT - 1);
        assert!(cells.iter().all(|c| [c.at[0], c.at[2]] != [0, 0] || c.lift));
        // a merlon in front at its top
        assert!(cells.iter().any(|c| c.at == [1, 65 + COMPACT_HEIGHT, 0]));
        // level by level, the pillar's cell last of each
        assert!(cells.windows(2).all(|w| w[0].at[1] <= w[1].at[1]));
        // looking toward -z, the ladder is at +z
        let (_, ladders) = compact_tower_cells(feet, [0.1, -1.0]);
        assert!(ladders.iter().all(|l| [l[0], l[2]] == [0, 1]));
        // each ladder turned toward the wall behind it, from the ladders kept under the middle
        for look in [[1.0, 0.2], [0.1, -1.0], [-1.0, 0.3], [0.2, 1.0]] {
            let (cells, ladders) = compact_tower_cells(feet, look);
            let [bx, bz] = compact_tower_back(look);
            for l in &ladders {
                let wall = [l[0] + bx, l[1], l[2] + bz];
                assert!(cells.iter().any(|c| c.at == wall) && !ladders.contains(&wall));
            }
            let facing = crate::Facing::toward([bx, bz]);
            for map in &crate::MAPS {
                let kept = crate::maps::build(map).get(crate::maps::ladder_vault(facing));
                assert_eq!(kept, Some(crate::maps::Block::turned("ladder", facing)));
            }
        }
    }

    #[test]
    fn the_new_wares_and_the_quick_buy_cards() {
        let holding = Holding::default();
        for (ware, goods) in [
            (Ware::DreamDefender, DREAM_DEFENDER),
            (Ware::BedBug, BED_BUG),
            (Ware::MagicMilk, MAGIC_MILK),
            (Ware::CompactTower, COMPACT_TOWER),
        ] {
            assert_eq!(ware.tab(), Tab::Utility);
            assert_eq!(ware.offer(&holding).goods, goods);
            assert!(quickable(ware));
        }
        assert_eq!(Ware::DragonBuff.tab(), Tab::Upgrades);
        assert!(!quickable(Ware::DragonBuff));
        assert!(Ware::DragonBuff.offer(&holding).enabled);
        let bought = Holding {
            upgrades: Upgrades {
                dragon_buff: true,
                ..Upgrades::default()
            },
            ..holding
        };
        assert!(!Ware::DragonBuff.offer(&bought).enabled);
        assert_eq!(parse_ware("fireball"), Some(Ware::Fireball));
        assert_eq!(parse_ware("Dream_Defender"), Some(Ware::DreamDefender));
        assert_eq!(parse_ware("1"), Some(Ware::Wool));
        assert_eq!(parse_ware("nothing"), None);
        assert_eq!(Click::of(1), Some(Click::Ware(Ware::Wool)));
        assert_eq!(Click::of(EDIT_CARD), Some(Click::Edit));
        assert_eq!(Click::of(SLOT_CARDS), Some(Click::Slot(0)));
        assert_eq!(
            Click::of(SLOT_CARDS + QUICK.len() as u32 - 1),
            Some(Click::Slot(QUICK.len() - 1))
        );
        assert_eq!(Click::of(SLOT_CARDS + QUICK.len() as u32), None);
        // the ids of the cards are past those of every ware
        assert!(WARES.iter().all(|w| w.id() < EDIT_CARD));
    }

    #[test]
    fn a_defender_at_home_on_each_map_stands_inside_its_base() {
        for map in &MAPS {
            for base in map.bases() {
                let home = body(base.spawn(), DEFENDER_HEIGHT);
                assert!(base.near([home[0], home[1] - DEFENDER_HEIGHT / 2.0, home[2]]));
                assert!(!fallen(home));
            }
        }
    }
}
