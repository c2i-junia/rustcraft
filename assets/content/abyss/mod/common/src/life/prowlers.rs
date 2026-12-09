//! The root prowlers of the Green Deep. For each player under the Veil (`deep::under_veil`)
//! while fewer than `CAP` prowlers are within `CAP_RADIUS` of it, one appears each call (once a
//! second) on a root (`FOOTING`, the gameplay's probe telling the roots) `RING` from the player
//! horizontally.
//!
//! A prowler prowls round its home, where it was first seen: it walks back farther than `LEASH`
//! from it, and otherwise rests or wanders, in turns of `REST_TICKS`. It hunts the nearest prey
//! within `SIGHT` (`Mode::Stalk`): first it keeps `BEHIND` behind it, behind where it looks, on
//! ground the gameplay's probe finds there (`stand`); after a while drawn in `CREEP` it creeps in.
//! Within `POUNCE` of its prey, while the prey does not face it (`faces`), it pounces: it attacks
//! for `POUNCE_TICKS` (`Mode::Pounce`), then backs off `BACK_OFF` away from it
//! (`Mode::BackOff`), and stalks again. A prey that faces it within `FACED_NEAR` stops it
//! where it is, and one that faces it for `FACED_TICKS` makes it back off. A prey farther than
//! `FORGET`, gone or no longer a prey (in creative, dead) is forgotten. Hurt, a prowler pounces
//! at the nearest prey within `HURT_NEAR` at once.
//!
//! The danger is the shove: its strike knocks back hard, and it hunts on the roots, over the
//! drop. A prowler remembers its home, its health when last seen, and its hunt, the prey by the
//! gameplay's key of that player.

use super::deep::{self, Footing, Probe};
use super::{distance, hash, nearest, remember, unit, Order, Seen, View, P3};
use crate::Shape;

/// The prowlers near a player, at most, and how near.
pub const CAP: u32 = 1;
pub const CAP_RADIUS: f32 = 64.0;
/// How far from the player, horizontally, a prowler appears.
pub const RING: (f32, f32) = (24.0, 48.0);
/// The root a prowler appears and stands on, with 2 cells of air over it (its box is 1.2 wide
/// and 1.1 tall).
pub const FOOTING: Footing = Footing { half: 0, height: 2 };
/// Half the height of its box: its centre over its feet.
pub const HALF_HEIGHT: f32 = 0.55;
/// How far it sees a prey, and forgets it.
pub const SIGHT: f32 = 24.0;
pub const FORGET: f32 = 32.0;
/// How far behind its prey it keeps while it stalks, and the ticks it keeps there before it
/// creeps in, at least and at most.
pub const BEHIND: f32 = 8.0;
pub const CREEP: (u64, u64) = (60, 200);
/// How near its prey it pounces, and the ticks it attacks.
pub const POUNCE: f32 = 7.0;
pub const POUNCE_TICKS: u64 = 40;
/// A prey faces it when its look, on the horizontal plane, is within `FACE_ANGLE` (radians) of
/// the way to it, within `FACED_NEAR`; faced `FACED_TICKS`, it backs off.
pub const FACE_ANGLE: f32 = 35.0 * std::f32::consts::PI / 180.0;
pub const FACED_NEAR: f32 = 10.0;
pub const FACED_TICKS: u64 = 20;
/// How far it backs off from its prey, and the ticks it gives it at most.
pub const BACK_OFF: f32 = 12.0;
pub const BACK_TICKS: u64 = 120;
/// How near it a prey is blamed for its wounds.
pub const HURT_NEAR: f32 = 16.0;
/// How far from its home it walks back, the ticks of a turn of resting or wandering, and the
/// share of turns it rests.
pub const LEASH: f32 = 16.0;
pub const REST_TICKS: u64 = 200;
pub const RESTING: f32 = 0.4;
/// How far from its home a prowler takes where it is as its home: it fell, or hunted far.
pub const LOST: f32 = 48.0;
/// How far up and down from a point its column is looked at for ground to stand on.
const STAND_UP: i32 = 3;
const STAND_DOWN: i32 = 6;
/// The columns tried for a player in a call.
const ATTEMPTS: u64 = 8;
const SPAWN_SALT: u64 = 51;
const TURN_SALT: u64 = 52;
const CREEP_SALT: u64 = 53;

/// What a prowler remembers: its home (the centre of its body when first seen), its health when
/// last seen, and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prowler {
    pub home: P3,
    pub health: u32,
    pub mode: Mode,
}

/// What a prowler does, its prey named by the gameplay's key of that player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// Round its home, with no prey.
    Prowl,
    /// After `prey` since the tick `since`; faced by it since the tick `faced`.
    Stalk {
        prey: u64,
        since: u64,
        faced: Option<u64>,
    },
    /// At `prey`, until the tick `until`.
    Pounce { prey: u64, until: u64 },
    /// Away from `prey`, to the point `to`, until the tick `until` at most.
    BackOff { prey: u64, to: P3, until: u64 },
}

/// Whether a player at `from` looking `look` faces the point `to`: the angle between its look
/// and the way to the point, both on the horizontal plane, is under `FACE_ANGLE`. A look
/// straight up or down faces nothing.
pub fn faces(look: P3, from: P3, to: P3) -> bool {
    let (lx, lz) = (look[0], look[2]);
    let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
    let (l, d) = (lx.hypot(lz), dx.hypot(dz));
    if l < 1e-3 || d < 1e-3 || !(l * d).is_finite() {
        return false;
    }
    (lx * dx + lz * dz) / (l * d) > FACE_ANGLE.cos()
}

/// The centre of a prowler's body standing in the column of `at`, on ground `probe` finds from
/// `STAND_UP` over `feet` down to `STAND_DOWN` under it.
fn stand_in(
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
    at: P3,
    feet: f32,
) -> Option<P3> {
    if !at.iter().chain([&feet]).all(|v| v.is_finite()) {
        return None;
    }
    let (x, z) = (at[0].floor() as i32, at[2].floor() as i32);
    let feet = feet.floor() as i32;
    let rows = (feet - 1 + STAND_UP, feet - 1 - STAND_DOWN);
    let [x, y, z] = probe.footing((x, z), rows, FOOTING)?;
    Some([x as f32 + 0.5, (y + 1) as f32 + HALF_HEIGHT, z as f32 + 0.5])
}

/// Where a prowler stands `far` from `from` toward the angle `angle` (on the horizontal plane),
/// by `probe`, its feet about at `feet`: that point, else one turned a little or nearer.
pub fn stand(
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
    from: P3,
    (angle, far): (f32, f32),
    feet: f32,
) -> Option<P3> {
    [1.0, 0.6].iter().find_map(|share| {
        [0.0, 0.5, -0.5, 1.0, -1.0].iter().find_map(|turn| {
            let (a, r) = (angle + turn, far * share);
            let at = [from[0] + r * a.cos(), from[1], from[2] + r * a.sin()];
            stand_in(probe, at, feet)
        })
    })
}

/// What each of `views`, the prowlers awake, is to do at `now`, with what `prowlers` remember
/// of them, where `players` are, the way each looks (`looks`) and their keys (`keys`), in the
/// same order, and `probe`, the ground it stands on; the prowlers no longer among the views are
/// forgotten.
pub fn think(
    now: u64,
    prowlers: &mut Vec<(u128, Prowler)>,
    views: &[View],
    (players, looks, keys): (&[Seen], &[P3], &[u64]),
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Vec<(u128, Order)> {
    let sound = |p: &Prowler| p.home.iter().all(|v| v.is_finite());
    let new = |view: &View| Prowler {
        home: view.at,
        health: view.health,
        mode: Mode::Prowl,
    };
    let slots = remember(prowlers, views, sound, new);
    views
        .iter()
        .zip(slots)
        .map(|(view, slot)| {
            let p = &mut prowlers[slot].1;
            if distance(p.home, view.at) > LOST {
                p.home = view.at;
            }
            // wounded: at the nearest prey, at once
            if view.health < p.health && !matches!(p.mode, Mode::Pounce { .. }) {
                let near = |s: &Seen| distance(s.at, view.at) <= HURT_NEAR;
                if let Some(&key) =
                    nearest(players, view.at, near).and_then(|i| keys.get(i as usize))
                {
                    p.mode = Mode::Pounce {
                        prey: key,
                        until: now.saturating_add(POUNCE_TICKS),
                    };
                }
            }
            p.health = view.health;
            let order = decide(p, view, now, (players, looks, keys), probe);
            (view.id, order)
        })
        .collect()
}

/// The order of the prowler `p`, seen as `view`, at `now`; its mode moves on as it goes.
fn decide(
    p: &mut Prowler,
    view: &View,
    now: u64,
    (players, looks, keys): (&[Seen], &[P3], &[u64]),
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Order {
    // the index of the player of key `key`, while it is a prey within `FORGET`
    let hunted = |key: u64| {
        keys.iter().position(|k| *k == key).filter(|&i| {
            players
                .get(i)
                .is_some_and(|s| s.prey && distance(s.at, view.at) <= FORGET)
        })
    };
    // a mode moves on at most three times a think: pounce, back off, stalk
    for _ in 0..3 {
        match p.mode {
            Mode::Prowl => {
                let near = |s: &Seen| distance(s.at, view.at) <= SIGHT;
                if let Some(&key) =
                    nearest(players, view.at, near).and_then(|i| keys.get(i as usize))
                {
                    p.mode = Mode::Stalk {
                        prey: key,
                        since: now,
                        faced: None,
                    };
                    continue;
                }
                return prowl(p, view, now);
            }
            Mode::Pounce { prey, until } => match hunted(prey) {
                Some(i) if now < until => return Order::Attack(i as u32),
                Some(i) => p.mode = back_off(prey, players[i].at, view, now, probe),
                None => p.mode = Mode::Prowl,
            },
            Mode::BackOff { prey, to, until } => match hunted(prey) {
                None => p.mode = Mode::Prowl,
                Some(_) => {
                    let there = (to[0] - view.at[0]).hypot(to[2] - view.at[2]) < 1.0;
                    if now < until && !there {
                        return Order::WalkTo(to);
                    }
                    p.mode = Mode::Stalk {
                        prey,
                        since: now,
                        faced: None,
                    };
                }
            },
            Mode::Stalk { prey, since, faced } => {
                let Some(i) = hunted(prey) else {
                    p.mode = Mode::Prowl;
                    continue;
                };
                let seen = players[i];
                let look = looks.get(i).copied().unwrap_or([0.0; 3]);
                let away = distance(seen.at, view.at);
                if away <= FACED_NEAR && faces(look, seen.at, view.at) {
                    let faced = faced.filter(|&t| t <= now).unwrap_or(now);
                    if now - faced >= FACED_TICKS {
                        p.mode = back_off(prey, seen.at, view, now, probe);
                        continue;
                    }
                    p.mode = Mode::Stalk {
                        prey,
                        since,
                        faced: Some(faced),
                    };
                    return Order::Stand;
                }
                p.mode = Mode::Stalk {
                    prey,
                    since,
                    faced: None,
                };
                if away <= POUNCE {
                    p.mode = Mode::Pounce {
                        prey,
                        until: now.saturating_add(POUNCE_TICKS),
                    };
                    continue;
                }
                // the prey's feet, where the centre of a prowler's body goes beside it
                let prey_feet = seen.at[1] - super::PLAYER_HALF_HEIGHT;
                let at_prey = [seen.at[0], prey_feet + HALF_HEIGHT, seen.at[2]];
                let wait = CREEP.0 + hash(view.id, CREEP_SALT, since) % (CREEP.1 - CREEP.0);
                if now.saturating_sub(since) >= wait {
                    return Order::WalkTo(at_prey);
                }
                // behind where it looks; for a look straight up or down, on its side of it
                let (lx, lz) = (look[0], look[2]);
                let angle = if lx.hypot(lz) > 1e-3 {
                    (-lz).atan2(-lx)
                } else {
                    (view.at[2] - seen.at[2]).atan2(view.at[0] - seen.at[0])
                };
                return match stand(probe, seen.at, (angle, BEHIND), prey_feet) {
                    Some(to) => Order::WalkTo(to),
                    None => Order::WalkTo(at_prey),
                };
            }
        }
    }
    Order::Stand
}

/// A prowler seen as `view` backing off at `now` from its prey, of key `prey`, at `from`: to a
/// point `BACK_OFF` farther from it, where it may stand, else where it is.
fn back_off(
    prey: u64,
    from: P3,
    view: &View,
    now: u64,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Mode {
    let angle = (view.at[2] - from[2]).atan2(view.at[0] - from[0]);
    let feet = view.at[1] - HALF_HEIGHT;
    let to = stand(probe, view.at, (angle, BACK_OFF), feet).unwrap_or(view.at);
    Mode::BackOff {
        prey,
        to,
        until: now.saturating_add(BACK_TICKS),
    }
}

/// A prowler with no prey, `p`, seen as `view`, at `now`: back home past `LEASH`; there, it
/// rests or wanders, in turns of `REST_TICKS`.
fn prowl(p: &Prowler, view: &View, now: u64) -> Order {
    if distance(p.home, view.at) > LEASH {
        return Order::WalkTo(p.home);
    }
    let offset = hash(view.id, TURN_SALT, u64::MAX) % REST_TICKS;
    let turn = now.wrapping_add(offset) / REST_TICKS;
    if unit(hash(view.id, TURN_SALT, turn)) < RESTING {
        Order::Stand
    } else {
        Order::Wander
    }
}

/// Where prowlers are to appear at `now`: a spot for each of `players` under the Veil around
/// which `count_near(point, radius)`, the prowlers within `radius` of the point, counts fewer
/// than `CAP` within `CAP_RADIUS`; `probe` tells the roots and the air.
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
    use super::super::clock;
    use super::super::deep::tests::{air, grass, FLOOR};
    use super::super::THINK_TICKS;
    use super::*;
    use crate::*;

    const NOW: u64 = 9 * clock::DAY;
    /// The floor's top, where the feet stand.
    const TOP: f32 = (FLOOR + 1) as f32;

    fn view(at: P3, health: u32) -> View {
        View {
            id: 0x9_0A1E_4000_0051,
            at,
            health,
        }
    }

    fn prey(at: P3) -> Seen {
        Seen { at, prey: true }
    }

    /// A prowler's centre, standing on the floor at `(x, z)`.
    fn on_floor(x: f32, z: f32) -> P3 {
        [x, TOP + HALF_HEIGHT, z]
    }

    /// A player's centre, standing on the floor at `(x, z)`.
    fn player_at(x: f32, z: f32) -> P3 {
        [x, TOP + super::super::PLAYER_HALF_HEIGHT, z]
    }

    fn floor() -> Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool> {
        Probe { ground: grass, air }
    }

    /// A root, a bar of blocks along x at y -151, z 30.
    fn root([x, y, z]: [i32; 3]) -> bool {
        y == -151 && z == 30 && (5..=35).contains(&x)
    }

    #[test]
    fn a_player_faces_what_is_within_35_degrees_of_its_look() {
        let at = [0.0, 0.0, 0.0];
        let ahead = [10.0, 3.0, 0.0];
        assert!(faces([1.0, 0.0, 0.0], at, ahead));
        // its look up or down does not count, only its heading
        assert!(faces([0.6, -0.8, 0.0], at, ahead));
        let turned = |deg: f32| {
            let a = deg.to_radians();
            [a.cos(), 0.0, a.sin()]
        };
        assert!(faces(turned(30.0), at, ahead) && faces(turned(-34.0), at, ahead));
        assert!(!faces(turned(36.0), at, ahead) && !faces(turned(-90.0), at, ahead));
        assert!(!faces([-1.0, 0.0, 0.0], at, ahead));
        // straight down, nothing; on the point itself, nothing
        assert!(!faces([0.0, -1.0, 0.0], at, ahead));
        assert!(!faces([1.0, 0.0, 0.0], at, at));
    }

    #[test]
    fn prowlers_appear_on_roots_under_the_veil_within_their_cap() {
        let shape = tested();
        let probe = floor();
        let player = prey(player_at(10.5, 10.5));
        assert_eq!(
            spawns(shape, NOW + 20, &[player], |_, _| 0, &probe).len(),
            1
        );
        let counted = |at: P3, radius: f32| {
            assert_eq!((at, radius), (player.at, CAP_RADIUS));
            CAP
        };
        assert!(spawns(shape, NOW + 20, &[player], counted, &probe).is_empty());
        // none for a player in the Veil, over it, or out of the shaft
        for at in [
            [10.5, 60.0, 10.5],
            [10.5, -60.0, 10.5],
            [600.5, -200.0, 10.5],
        ] {
            assert!(spawns(shape, NOW + 20, &[prey(at)], |_, _| 0, &probe).is_empty());
        }
        // on a root only, at least 24 from the player, when the probe's ground is the roots
        let roots = Probe {
            ground: root,
            air: |c: [i32; 3]| !root(c),
        };
        let mut found = 0;
        for now in (NOW..NOW + 4000).step_by(20) {
            let near = prey([20.5, -150.0, 0.5]);
            for at in spawns(shape, now, &[near], |_, _| 0, &roots) {
                found += 1;
                assert!(
                    root([at[0] as i32, at[1] as i32 - 1, at[2] as i32]),
                    "{at:?}"
                );
                let aside = (at[0] - near.at[0]).hypot(at[2] - near.at[2]);
                assert!(aside >= RING.0 - 1.0, "{aside}");
            }
        }
        assert!(found > 0);
    }

    #[test]
    fn a_prowler_prowls_round_its_home_with_no_prey() {
        let home = on_floor(20.5, 30.5);
        let mut prowlers = Vec::new();
        let (mut rests, mut wanders) = (0, 0);
        // a player too far to be seen, and one in creative beside it: no prey
        let far = prey(player_at(60.5, 30.5));
        let creative = Seen {
            prey: false,
            ..prey(player_at(23.5, 30.5))
        };
        let players = [far, creative];
        let looks = [[1.0, 0.0, 0.0]; 2];
        for k in 0..10_000 {
            let now = NOW + k * THINK_TICKS;
            let at = [view(home, 24)];
            match think(
                now,
                &mut prowlers,
                &at,
                (&players, &looks, &[1, 2]),
                &floor(),
            )[0]
            .1
            {
                Order::Stand => rests += 1,
                Order::Wander => wanders += 1,
                other => panic!("{other:?}"),
            }
        }
        assert!(rests > 1000 && wanders > 1000, "{rests} {wanders}");
        // away from its home, it walks back
        let away = on_floor(40.5, 30.5);
        let orders = think(
            NOW,
            &mut prowlers,
            &[view(away, 24)],
            (&[], &[], &[]),
            &floor(),
        );
        assert_eq!(orders[0].1, Order::WalkTo(home));
    }

    /// The prowler at `at` thinks once at `now` about one prey at `player` looking `look`: its
    /// order.
    fn once(prowlers: &mut Vec<(u128, Prowler)>, now: u64, at: P3, player: P3, look: P3) -> Order {
        let players = [prey(player)];
        think(
            now,
            prowlers,
            &[view(at, 24)],
            (&players, &[look], &[7]),
            &floor(),
        )[0]
        .1
    }

    #[test]
    fn a_prowler_stalks_behind_where_its_prey_looks_then_creeps_in() {
        let mut prowlers = Vec::new();
        let player = player_at(0.5, 0.5);
        let at = on_floor(0.5, 20.5);
        // the player looks toward +x: the prowler goes 8 behind it, toward -x
        let order = once(&mut prowlers, NOW, at, player, [1.0, 0.0, 0.0]);
        let Order::WalkTo(to) = order else {
            panic!("{order:?}");
        };
        assert!(
            (to[0] - (0.5 - BEHIND)).abs() < 1.0 && (to[2] - 0.5).abs() < 1.0,
            "{to:?}"
        );
        assert_eq!(to[1], TOP + HALF_HEIGHT, "on the floor");
        assert!(matches!(prowlers[0].1.mode, Mode::Stalk { prey: 7, .. }));
        // a while later, it creeps in at the prey's feet
        let order = once(&mut prowlers, NOW + CREEP.1, at, player, [1.0, 0.0, 0.0]);
        assert_eq!(order, Order::WalkTo([0.5, TOP + HALF_HEIGHT, 0.5]));
        // with no ground behind the prey, it goes for it at once
        let nothing = Probe {
            ground: |_: [i32; 3]| false,
            air: |_: [i32; 3]| true,
        };
        let mut fresh = Vec::new();
        let players = [prey(player)];
        let orders = think(
            NOW,
            &mut fresh,
            &[view(at, 24)],
            (&players, &[[1.0, 0.0, 0.0]], &[7]),
            &nothing,
        );
        assert_eq!(orders[0].1, Order::WalkTo([0.5, TOP + HALF_HEIGHT, 0.5]));
    }

    #[test]
    fn a_prowler_pounces_at_a_prey_that_does_not_face_it_then_backs_off() {
        let mut prowlers = Vec::new();
        let player = player_at(0.5, 0.5);
        // 6 behind a player looking toward +z: it pounces, for `POUNCE_TICKS`
        let at = on_floor(0.5, -5.5);
        let ahead = [0.0, 0.0, 1.0];
        once(&mut prowlers, NOW, at, player, ahead);
        for k in 0..POUNCE_TICKS / THINK_TICKS {
            let order = once(&mut prowlers, NOW + k * THINK_TICKS, at, player, ahead);
            assert_eq!(order, Order::Attack(0), "{k}");
        }
        // then it backs off, away from the prey, 12 farther
        let order = once(&mut prowlers, NOW + POUNCE_TICKS, at, player, ahead);
        let Order::WalkTo(to) = order else {
            panic!("{order:?}");
        };
        assert!((to[2] - (at[2] - BACK_OFF)).abs() < 1.0, "{to:?}");
        // until it is there, even with the prey's back to it
        let later = NOW + POUNCE_TICKS + 40;
        assert_eq!(
            once(&mut prowlers, later, at, player, ahead),
            Order::WalkTo(to)
        );
        // there, it stalks again
        let order = once(&mut prowlers, later + 4, to, player, ahead);
        assert!(matches!(order, Order::WalkTo(_)), "{order:?}");
        assert!(matches!(prowlers[0].1.mode, Mode::Stalk { .. }));
        // a prey that faces it is never pounced at: it stands, then backs off
        let mut prowlers = Vec::new();
        let facing = [0.0, 0.0, -1.0];
        for k in 0..FACED_TICKS / THINK_TICKS {
            let order = once(&mut prowlers, NOW + k * THINK_TICKS, at, player, facing);
            assert_eq!(order, Order::Stand, "{k}");
        }
        let order = once(&mut prowlers, NOW + FACED_TICKS, at, player, facing);
        let Order::WalkTo(to) = order else {
            panic!("{order:?}");
        };
        assert!(to[2] < at[2] - BACK_OFF + 1.0, "{to:?}");
        assert!(matches!(prowlers[0].1.mode, Mode::BackOff { .. }));
    }

    #[test]
    fn a_prey_facing_it_within_10_for_a_second_sends_it_12_away() {
        let mut prowlers = Vec::new();
        let player = player_at(0.5, 0.5);
        let at = on_floor(0.5, 9.5);
        let facing = [0.0, -0.3, 0.95];
        // faced 9 away, a while under a second: it stands, then a look away resets it
        for k in 0..3 {
            let order = once(&mut prowlers, NOW + k * THINK_TICKS, at, player, facing);
            assert_eq!(order, Order::Stand);
        }
        once(&mut prowlers, NOW + 12, at, player, [1.0, 0.0, 0.0]);
        let start = NOW + 16;
        for k in 0..FACED_TICKS / THINK_TICKS {
            let order = once(&mut prowlers, start + k * THINK_TICKS, at, player, facing);
            assert_eq!(order, Order::Stand);
        }
        let order = once(&mut prowlers, start + FACED_TICKS, at, player, facing);
        let Order::WalkTo(to) = order else {
            panic!("{order:?}");
        };
        let from_prey = (to[0] - player[0]).hypot(to[2] - player[2]);
        assert!(from_prey > 9.0 + BACK_OFF - 1.0, "{to:?}");
        // a look 11 away does not count: it stalks on
        let mut prowlers = Vec::new();
        let far = on_floor(0.5, 11.5);
        let order = once(&mut prowlers, NOW, far, player, facing);
        assert!(matches!(order, Order::WalkTo(_)), "{order:?}");
    }

    #[test]
    fn a_prowler_forgets_a_prey_gone_far_or_out_of_harm_s_way_and_pounces_when_hurt() {
        let mut prowlers = Vec::new();
        let player = player_at(0.5, 0.5);
        let at = on_floor(0.5, 20.5);
        let ahead = [1.0, 0.0, 0.0];
        once(&mut prowlers, NOW, at, player, ahead);
        assert!(matches!(prowlers[0].1.mode, Mode::Stalk { .. }));
        // in creative: forgotten
        let watching = [Seen {
            prey: false,
            ..prey(player)
        }];
        think(
            NOW + 4,
            &mut prowlers,
            &[view(at, 24)],
            (&watching, &[ahead], &[7]),
            &floor(),
        );
        assert_eq!(prowlers[0].1.mode, Mode::Prowl);
        // gone 40 away: forgotten
        once(&mut prowlers, NOW + 8, at, player, ahead);
        once(&mut prowlers, NOW + 12, at, player_at(0.5, 60.5), ahead);
        assert_eq!(prowlers[0].1.mode, Mode::Prowl);
        // hurt: it pounces at the nearest prey within 16, at once, faced or not
        let near = player_at(0.5, 10.5);
        let players = [prey(near)];
        let orders = think(
            NOW + 16,
            &mut prowlers,
            &[view(at, 20)],
            (&players, &[[0.0, 0.0, 1.0]], &[9]),
            &floor(),
        );
        assert_eq!(orders[0].1, Order::Attack(0));
    }
}
