//! The garden tortoises of the Green Deep. For each player under the Veil (`deep::under_veil`)
//! while fewer than `CAP` tortoises are within `CAP_RADIUS` of it, one appears each call (once a
//! second) on grass `RING` from the player horizontally, where the grass is wide (`FOOTING`):
//! the Lagoon's floor and the widest terraces.
//!
//! A tortoise grazes round its home, where it was first seen: its time goes in turns of
//! `GRAZE_TICKS`, each drawn from its id, a long graze where it stands (`GRAZING` of them), or a
//! slow walk to a point within `HOME_RADIUS` of its home. Its garden is harvested by a right
//! click (`harvest`) once a world day; it lays an egg once a world day (`lays`), at an hour
//! drawn from its id, on grass beside it (`egg_spot`) while fewer than `EGG_CAP` eggs lie within
//! `EGG_RADIUS` (the gameplay counts them).
//!
//! A tortoise remembers its home, and the days it was last harvested and last laid.

use super::deep::{self, Footing, Probe};
use super::{clock, distance, hash, remember, unit, Order, Seen, View, P3};
use crate::Shape;

/// The tortoises near a player, at most, and how near.
pub const CAP: u32 = 2;
pub const CAP_RADIUS: f32 = 96.0;
/// How far from the player, horizontally, a tortoise appears.
pub const RING: (f32, f32) = (24.0, 56.0);
/// The grass a tortoise appears on: 5 by 5 cells, with 3 of air over them (its box is 2.6
/// wide and 2.2 tall).
pub const FOOTING: Footing = Footing { half: 2, height: 3 };
/// The ticks of a turn of grazing or walking, and the share of turns spent grazing.
pub const GRAZE_TICKS: u64 = 400;
pub const GRAZING: f32 = 0.6;
/// How far from its home a tortoise walks, at most.
pub const HOME_RADIUS: f32 = 12.0;
/// How far from its home a tortoise is when it takes where it is as its home: it fell, or was
/// pushed away.
pub const LOST: f32 = 40.0;
/// The eggs within `EGG_RADIUS` of a tortoise past which it lays none.
pub const EGG_CAP: u32 = 3;
pub const EGG_RADIUS: i32 = 16;
/// The chance a harvest holds a lantern fruit.
pub const FRUIT_CHANCE: f32 = 0.15;
/// The columns tried for a player in a call.
const ATTEMPTS: u64 = 8;
const TURN_SALT: u64 = 31;
const SPAWN_SALT: u64 = 32;
const EGG_SALT: u64 = 33;
const HARVEST_SALT: u64 = 34;

/// What a tortoise remembers: its home (the centre of its body when first seen), and the world
/// days (`now / clock::DAY`) it was last harvested and last laid an egg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tortoise {
    pub home: P3,
    pub harvested: Option<u64>,
    pub laid: Option<u64>,
}

impl Tortoise {
    /// A tortoise first seen at `at`: its garden ripe, its egg of the day to lay.
    pub fn new(at: P3) -> Self {
        Tortoise {
            home: at,
            harvested: None,
            laid: None,
        }
    }
}

/// What a harvest of a garden gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub glowcaps: u32,
    pub blossoms: u32,
    pub fruits: u32,
}

/// The world day of `now`.
fn day(now: u64) -> u64 {
    now / clock::DAY
}

/// What each of `views`, the tortoises awake, is to do at `now`, with what `tortoises`
/// remember of them; the tortoises no longer among the views are forgotten.
pub fn think(
    now: u64,
    tortoises: &mut Vec<(u128, Tortoise)>,
    views: &[View],
) -> Vec<(u128, Order)> {
    let sound = |t: &Tortoise| t.home.iter().all(|v| v.is_finite());
    let slots = remember(tortoises, views, sound, |view| Tortoise::new(view.at));
    views
        .iter()
        .zip(slots)
        .map(|(view, slot)| {
            let t = &mut tortoises[slot].1;
            if distance(t.home, view.at) > LOST {
                t.home = view.at;
            }
            (view.id, graze(t, view.id, now))
        })
        .collect()
}

/// The order of the tortoise `t` of id `id` at `now`: the turn it is in, grazing where it
/// stands or walking to a point round its home.
fn graze(t: &Tortoise, id: u128, now: u64) -> Order {
    // each tortoise's turns start at a tick of its own
    let offset = hash(id, TURN_SALT, u64::MAX) % GRAZE_TICKS;
    let turn = now.wrapping_add(offset) / GRAZE_TICKS;
    let h = hash(id, TURN_SALT, turn);
    if unit(h) < GRAZING {
        return Order::Stand;
    }
    let (far, angle) = (
        HOME_RADIUS * unit(h << 24).sqrt(),
        unit(h << 12) * std::f32::consts::TAU,
    );
    let [x, y, z] = t.home;
    Order::WalkTo([x + far * angle.cos(), y, z + far * angle.sin()])
}

/// The crop of the garden of the tortoise `t` of id `id`, harvested at `now`: `None` when it was
/// already harvested this world day, nothing being ripe.
pub fn harvest(t: &mut Tortoise, id: u128, now: u64) -> Option<Crop> {
    let today = day(now);
    if t.harvested == Some(today) {
        return None;
    }
    t.harvested = Some(today);
    let h = hash(id, HARVEST_SALT, today);
    Some(Crop {
        glowcaps: 1 + (h & 1) as u32,
        blossoms: 1 + ((h >> 1) & 1) as u32,
        fruits: u32::from(unit(h << 8) < FRUIT_CHANCE),
    })
}

/// Whether the tortoise `t` of id `id` lays its egg of the day at `now`: once a world day, from
/// an hour of the day drawn from its id. The day is marked laid whether an egg could be laid
/// or not.
pub fn lays(t: &mut Tortoise, id: u128, now: u64) -> bool {
    let today = day(now);
    let hour = hash(id, EGG_SALT, today) % clock::DAY;
    if t.laid == Some(today) || clock::day_time(now) < hour {
        return false;
    }
    t.laid = Some(today);
    true
}

/// The cell beside a tortoise whose body's centre is `at` where its egg goes: a cell of air on
/// grass (`probe`), out of its box (2 from its middle), the first of the eight around it that
/// is one.
pub fn egg_spot(
    at: P3,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Option<[i32; 3]> {
    let [x, z] = [at[0].floor() as i32, at[2].floor() as i32];
    // the feet are a little over half the box under the centre; look a cell up and down
    let feet = (at[1] - 1.1).round() as i32;
    let one = Footing { half: 0, height: 1 };
    [
        (2, 0),
        (-2, 0),
        (0, 2),
        (0, -2),
        (2, 2),
        (-2, -2),
        (2, -2),
        (-2, 2),
    ]
    .into_iter()
    .find_map(|(dx, dz)| probe.footing((x + dx, z + dz), (feet, feet - 2), one))
    .map(|[x, y, z]| [x, y + 1, z])
}

/// Where tortoises are to appear at `now`: a spot for each of `players` under the Veil around
/// which `count_near(point, radius)`, the tortoises within `radius` of the point, counts fewer
/// than `CAP` within `CAP_RADIUS`; `probe` tells the grass and the air.
pub fn spawns(
    shape: &Shape,
    now: u64,
    players: &[Seen],
    count_near: impl Fn(P3, f32) -> u32,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Vec<P3> {
    players
        .iter()
        .enumerate()
        .filter(|(_, p)| deep::under_veil(shape, p.at) && count_near(p.at, CAP_RADIUS) < CAP)
        .filter_map(|player| {
            deep::spot(
                shape,
                now,
                player,
                RING,
                ATTEMPTS,
                SPAWN_SALT,
                FOOTING,
                deep::under_veil,
                probe,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::deep::tests::{air, grass, FLOOR, LEDGE};
    use super::*;
    use crate::*;

    const DAY: u64 = 9 * clock::DAY;

    fn view(at: P3) -> View {
        View {
            id: 0x7071_5E00_0000_0042,
            at,
            health: 80,
        }
    }

    #[test]
    fn tortoises_appear_on_wide_grass_under_the_veil_within_their_cap() {
        let shape = tested();
        let probe = Probe { ground: grass, air };
        let player = Seen {
            at: [10.5, (FLOOR + 1) as f32, 10.5],
            prey: true,
        };
        let spawned = spawns(shape, DAY + 20, &[player], |_, _| 0, &probe);
        assert_eq!(spawned.len(), 1);
        for now in (DAY..DAY + 4000).step_by(20) {
            for at in spawns(shape, now, &[player], |_, _| CAP - 1, &probe) {
                assert_eq!(at[1], (FLOOR + 1) as f32);
                let aside = (at[0] - player.at[0]).hypot(at[2] - player.at[2]);
                assert!((RING.0 - 1.0..=RING.1 + 1.0).contains(&aside), "{aside}");
                assert!(deep::under_veil(shape, at));
            }
        }
        // the cap, counted around the player
        let counted = |at: P3, radius: f32| {
            assert_eq!((at, radius), (player.at, CAP_RADIUS));
            CAP
        };
        assert!(spawns(shape, DAY + 20, &[player], counted, &probe).is_empty());
        // none for a player over the Veil, in it, or out of the shaft
        for at in [
            [10.5, 60.0, 10.5],
            [10.5, -60.0, 10.5],
            [600.5, -200.0, 10.5],
        ] {
            let seen = Seen { at, ..player };
            assert!(spawns(shape, DAY + 20, &[seen], |_, _| 0, &probe).is_empty());
        }
        // none on narrow grass: a ledge of 2 wide never holds one
        let narrow = |[_, y, z]: [i32; 3]| y == LEDGE && (0..2).contains(&z);
        let on_ledge = Seen {
            at: [10.5, (LEDGE + 1) as f32, 0.5],
            ..player
        };
        let narrow = Probe {
            ground: narrow,
            air: |c: [i32; 3]| !narrow(c),
        };
        for now in (DAY..DAY + 2000).step_by(20) {
            assert!(spawns(shape, now, &[on_ledge], |_, _| 0, &narrow).is_empty());
        }
    }

    #[test]
    fn a_tortoise_grazes_round_its_home() {
        let home = [20.5, -248.9, 30.5];
        let mut tortoises = Vec::new();
        let (mut grazes, mut walks) = (0, 0);
        let mut at = home;
        for k in 0..20_000 {
            let now = DAY + k * 4;
            let orders = think(now, &mut tortoises, &[view(at)]);
            match orders[..] {
                [(_, Order::Stand)] => grazes += 1,
                [(_, Order::WalkTo(to))] => {
                    walks += 1;
                    assert!(distance(to, home) <= HOME_RADIUS + 1e-3, "{to:?}");
                    assert_eq!(to[1], home[1]);
                    // it walks there, a step at a time
                    at = to;
                }
                _ => panic!("{orders:?}"),
            }
        }
        assert_eq!(tortoises[0].1.home, home);
        // mostly grazing, in long turns
        assert!(grazes > walks && walks > 4000, "{grazes} {walks}");
        let turns: Vec<Order> = (0..GRAZE_TICKS / 4)
            .map(|k| think(DAY + k * 4, &mut tortoises, &[view(home)])[0].1)
            .collect();
        let changes = turns.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(changes <= 1, "{turns:?}");
        // a tortoise far from its home, fallen from a terrace, takes a new one
        let fallen = [20.5, -248.9, 90.5];
        think(DAY, &mut tortoises, &[view(fallen)]);
        assert_eq!(tortoises[0].1.home, fallen);
        // forgotten once gone
        think(DAY, &mut tortoises, &[]);
        assert!(tortoises.is_empty());
    }

    #[test]
    fn a_garden_is_harvested_once_a_day() {
        let id = view([0.0; 3]).id;
        let mut t = Tortoise::new([0.0; 3]);
        let (mut glowcaps, mut fruits) = (0, 0);
        for d in 0..200u64 {
            let now = DAY + d * clock::DAY + 100;
            let crop = harvest(&mut t, id, now).expect("ripe each day");
            assert!((1..=2).contains(&crop.glowcaps) && (1..=2).contains(&crop.blossoms));
            assert!(crop.fruits <= 1);
            (glowcaps, fruits) = (glowcaps + crop.glowcaps, fruits + crop.fruits);
            // nothing ripe again until the next day
            assert_eq!(harvest(&mut t, id, now + 1), None);
            assert_eq!(harvest(&mut t, id, now + clock::DAY - 101), None);
        }
        assert!(glowcaps > 250 && glowcaps < 350, "{glowcaps}");
        // a lantern fruit now and then, rarely
        assert!((10..=60).contains(&fruits), "{fruits}");
    }

    #[test]
    fn a_tortoise_lays_once_a_day_beside_it_on_grass() {
        let id = view([0.0; 3]).id;
        let mut t = Tortoise::new([0.0; 3]);
        for d in 0..50u64 {
            let start = DAY + d * clock::DAY;
            let laid: Vec<u64> = (0..clock::DAY / 4)
                .map(|k| start + k * 4)
                .filter(|&now| lays(&mut t, id, now))
                .collect();
            assert_eq!(laid.len(), 1, "day {d}");
        }
        // on the floor's grass beside the tortoise, out of its box
        let probe = Probe { ground: grass, air };
        let at = [20.5, FLOOR as f32 + 1.0 + 1.1, 30.5];
        let egg = egg_spot(at, &probe).unwrap();
        assert_eq!(egg[1], FLOOR + 1);
        let aside = (egg[0] as f32 + 0.5 - at[0]).hypot(egg[2] as f32 + 0.5 - at[2]);
        assert!(aside >= 2.0, "{egg:?}");
        // nowhere without grass beside it
        let none = Probe {
            ground: |_: [i32; 3]| false,
            air,
        };
        assert_eq!(egg_spot(at, &none), None);
    }
}
