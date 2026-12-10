//! The signatures of the islets of the outer ring: what tells each mode from afar, as
//! `super::signature` does for the inner ring. They stand high, most of them floating, so that
//! they show over the frames of their portals from the Heart, below them.

use super::{
    hash, Cell, BLACK, BROWN, GRAY, GREEN, LIGHT_BLUE, LIGHT_GRAY, MAGENTA, ORANGE, PURPLE, RED,
    WHITE, YELLOW,
};

/// The signature of the islet of `game` of the outer ring, `(a, c)` from its centre (`SIG`
/// behind the frame) and `h` over its top (`h >= 1`).
pub(crate) fn signature(game: &str, a: i32, c: i32, h: i32) -> Option<Cell> {
    match game {
        "orb" => orb(a, c, h),
        "weightless" => weightless(a, c, h),
        "bombercraft" => bombercraft(a, c, h),
        "chambers" => chambers(a, c, h),
        "overload" => overload(a, c, h),
        "redline" => redline(a, c, h),
        "vertigo" => vertigo(a, c, h),
        "pit" => pit_tower(a, c, h),
        _ => None,
    }
}

/// The ground the signature of `game` lays on its islet's top, `(a, c)` from its centre, if
/// any: the floor of glass over the shaft of The Pit.
pub(crate) fn ground(game: &str, a: i32, c: i32) -> Option<Cell> {
    match game {
        "pit" => pit_floor(a, c),
        _ => None,
    }
}

/// What the signature of `game` puts under its islet's top (`h <= 0`), where it digs into it:
/// the shaft of The Pit.
pub(crate) fn below(game: &str, a: i32, c: i32, h: i32) -> Option<Cell> {
    match game {
        "pit" => pit_shaft(a, c, h),
        _ => None,
    }
}

/// The distance of `(a, c, h)` from the point `(ca, cc, ch)`.
fn distance(a: i32, c: i32, h: i32, (ca, cc, ch): (f32, f32, f32)) -> f32 {
    let (da, dc, dh) = (a as f32 - ca, c as f32 - cc, h as f32 - ch);
    (da * da + dc * dc + dh * dh).sqrt()
}

/// The Orb: the great orb of ether floating high over the islet, ringed by a band of green, and
/// under it the two goals that face each other across the pitch, Braise's of orange and Givre's
/// of light blue, `(a, c)` from the middle of the pitch.
fn orb(a: i32, c: i32, h: i32) -> Option<Cell> {
    const ORB: (f32, f32, f32) = (-1.0, 0.0, 26.0);
    let r = distance(a, c, h, ORB);
    if r <= 4.6 {
        // a shell of light, a seam of green round its middle
        return (r > 3.4).then_some(if h == ORB.2 as i32 {
            Cell::Concrete(GREEN)
        } else {
            Cell::Glowcrystal
        });
    }
    // the ring orbiting it, tilted, a block in two
    let (da, dc) = (a as f32 - ORB.0, c as f32 - ORB.1);
    let ring_h = ORB.2 + 0.35 * dc;
    let ring_r = (da * da + dc * dc).sqrt();
    if (ring_r - 7.0).abs() <= 0.6 && (h as f32 - ring_h).abs() <= 0.5 {
        return Some(Cell::Concrete(GREEN));
    }
    // the trail of sparks it left as it rose from the pitch
    if (a, c) == (-1, 0) && (5..=19).contains(&h) && h % 3 == 0 {
        return Some(Cell::Glowcrystal);
    }
    // the goals, at either end of the pitch across the way: two posts, a crossbar and a net
    for (side, colour) in [(-1, ORANGE), (1, LIGHT_BLUE)] {
        if c != side * 10 && c != side * 11 {
            continue;
        }
        let (front, back) = (-7, -3);
        if !(front..=back).contains(&a) || h > 9 {
            continue;
        }
        let post = a == front || a == back;
        let net = c == side * 11;
        return match h {
            9 if c == side * 10 => Some(Cell::ColouredLantern(colour)),
            8 => Some(Cell::Concrete(colour)),
            _ if post && c == side * 10 => Some(Cell::Concrete(WHITE)),
            _ if net => Some(Cell::StainedGlass(colour)),
            _ => None,
        };
    }
    None
}

/// The Room Without Up: a room of glass floating askew, its edges of grey stone and its corners
/// lit, the floors of its teams stuck to its walls whichever way they face, and a few blocks
/// drifting round it.
fn weightless(a: i32, c: i32, h: i32) -> Option<Cell> {
    const CENTRE: (f32, f32, f32) = (1.0, 0.0, 23.0);
    const HALF: f32 = 4.5;
    // turned about the way, then about the cross: no face looks up
    let (tilt, roll) = (0.55f32, 0.45f32);
    let (x, y, z) = (
        a as f32 - CENTRE.0,
        h as f32 - CENTRE.2,
        c as f32 - CENTRE.1,
    );
    let (y, z) = (
        y * tilt.cos() - z * tilt.sin(),
        y * tilt.sin() + z * tilt.cos(),
    );
    let (x, y) = (
        x * roll.cos() - y * roll.sin(),
        x * roll.sin() + y * roll.cos(),
    );
    let (u, v, w) = (x.abs(), y.abs(), z.abs());
    let out = u.max(v).max(w);
    if out <= HALF + 0.5 {
        if out <= HALF - 0.5 {
            // the floors of the teams, stuck to three walls
            let floor = |near: f32, along1: f32, along2: f32| {
                near > HALF - 1.5 && along1 <= 2.0 && along2 <= 2.0
            };
            if floor(x, v, w) {
                return Some(Cell::Concrete(ORANGE));
            }
            if floor(-y, u, w) {
                return Some(Cell::Concrete(LIGHT_BLUE));
            }
            if floor(z, u, v) {
                return Some(Cell::Concrete(WHITE));
            }
            return None;
        }
        let edges = [u, v, w].iter().filter(|&&d| d > HALF - 0.5).count();
        return Some(match edges {
            3 => Cell::Glowcrystal,
            2 => Cell::Concrete(LIGHT_GRAY),
            _ => Cell::StainedGlass(WHITE),
        });
    }
    // the blocks drifting round it
    const DRIFT: [(i32, i32, i32, u8); 5] = [
        (-4, 7, 30, ORANGE),
        (6, -7, 28, LIGHT_BLUE),
        (-3, -8, 17, LIGHT_GRAY),
        (7, 6, 16, WHITE),
        (0, 2, 33, LIGHT_GRAY),
    ];
    DRIFT
        .iter()
        .find(|&&(da, dc, dh, _)| (a, c, h) == (da, dc, dh))
        .map(|&(_, _, _, colour)| Cell::Concrete(colour))
}

/// Bombercraft: a giant black bomb floating over a grid of stone pillars, its fuse lit with a
/// spark of fire, `(a, c)` from the middle of the grid.
fn bombercraft(a: i32, c: i32, h: i32) -> Option<Cell> {
    const BOMB: (f32, f32, f32) = (1.0, 0.0, 22.0);
    const RADIUS: f32 = 5.2;
    let r = distance(a, c, h, BOMB);
    if r <= RADIUS {
        // a shine on its front, high on the left
        let shine = distance(a, c, h, (BOMB.0 - 4.4, -2.0, BOMB.2 + 2.4)) <= 1.3;
        return Some(if shine {
            Cell::Concrete(GRAY)
        } else {
            Cell::Concrete(BLACK)
        });
    }
    // the cap of its fuse, the fuse curling up and its spark
    let top = (BOMB.2 + RADIUS) as i32;
    if (a - 1).abs() <= 1 && c.abs() <= 1 && (h == top || h == top + 1) {
        return Some(Cell::IronBlock);
    }
    const FUSE: [(i32, i32, i32); 4] = [(1, 0, 2), (1, 1, 3), (1, 2, 4), (0, 3, 5)];
    if FUSE.contains(&(a, c, h - top)) {
        return Some(Cell::Concrete(BROWN));
    }
    let (sa, sc, sh) = (a, c - 4, h - top - 6);
    if (sa, sc, sh) == (0, 0, 0) {
        return Some(Cell::Glowcrystal);
    }
    if sa.abs() + sc.abs() + sh.abs() == 1 {
        return Some(Cell::ColouredLantern(ORANGE));
    }
    if sa.abs() + sc.abs() + sh.abs() == 2 && sa.abs() != 1 && sc.abs() != 1 && sh.abs() != 1 {
        return Some(Cell::Concrete(YELLOW));
    }
    // the grid of pillars under it, a lantern on every other one
    let pillar = [-6, -2, 2, 6].contains(&a) && [-4, 0, 4, 8].contains(&c);
    if pillar {
        return match h {
            1..=3 => Some(Cell::Stone),
            4 if (a + c).rem_euclid(4) == 0 => Some(Cell::ColouredLantern(ORANGE)),
            _ => None,
        };
    }
    None
}

/// The Chambers: a test chamber of white panels floating on four legs, a dark seam between the
/// panels, and on its face toward the Heart a portal of orange and one of blue, `(a, c)` from
/// the middle of its floor.
fn chambers(a: i32, c: i32, h: i32) -> Option<Cell> {
    const FRONT: i32 = -1;
    const BACK: i32 = 6;
    const SIDE: i32 = 7;
    const FLOOR: i32 = 15;
    const ROOF: i32 = 30;
    // its legs
    if (a == FRONT + 1 || a == BACK - 1) && c.abs() == SIDE - 1 && (1..FLOOR).contains(&h) {
        return Some(Cell::Concrete(GRAY));
    }
    if !(FRONT..=BACK).contains(&a) || c.abs() > SIDE || !(FLOOR..=ROOF).contains(&h) {
        return None;
    }
    let faces = [
        a == FRONT || a == BACK,
        c.abs() == SIDE,
        h == FLOOR || h == ROOF,
    ];
    let on = faces.iter().filter(|&&face| face).count();
    if on == 0 {
        return None;
    }
    if on >= 2 {
        return Some(Cell::Concrete(GRAY));
    }
    // the portals on its front: ovals, a rim of their colour round a film of light
    if a == FRONT {
        for (middle, colour) in [(-3.5f32, ORANGE), (3.5, LIGHT_BLUE)] {
            let (dc, dh) = (
                (c as f32 - middle) / 2.2,
                (h as f32 - (FLOOR + ROOF) as f32 / 2.0) / 4.2,
            );
            let r = (dc * dc + dh * dh).sqrt();
            if r <= 1.0 {
                return Some(if r > 0.72 {
                    Cell::Concrete(colour)
                } else {
                    Cell::StainedGlass(colour)
                });
            }
        }
    }
    // the panels, three by three, with a dark seam between them
    let seam = |v: i32| v.rem_euclid(4) == 0;
    let (u, v) = if a == FRONT || a == BACK {
        (c, h)
    } else if c.abs() == SIDE {
        (a, h)
    } else {
        (a, c)
    };
    Some(if seam(u) || seam(v) {
        Cell::Concrete(LIGHT_GRAY)
    } else {
        Cell::Concrete(WHITE)
    })
}

/// Overload: the chimney of two purple walls the players kick up between, a fire glowing at its
/// foot, the thermal rising from it in sparks, and over it the crown of overcharged crystals,
/// lightning leaping off it, `(a, c)` from the middle of the chimney.
fn overload(a: i32, c: i32, h: i32) -> Option<Cell> {
    const WALL: i32 = 3;
    const WALL_TOP: i32 = 13;
    // the walls, a seam of light up their inner faces
    if (c.abs() == WALL || c.abs() == WALL + 1)
        && (-3..=3).contains(&a)
        && (1..=WALL_TOP).contains(&h)
    {
        return Some(if c.abs() == WALL && a == 0 && h % 3 == 1 {
            Cell::Glowcrystal
        } else {
            Cell::Concrete(PURPLE)
        });
    }
    // the fire at its foot
    if h == 1 && a.abs() <= 1 && c.abs() <= 1 {
        return Some(if (a, c) == (0, 0) {
            Cell::Glowcrystal
        } else if a == 0 || c == 0 {
            Cell::Log
        } else {
            Cell::Concrete(ORANGE)
        });
    }
    if h == 2 && (a, c) == (0, 0) {
        return Some(Cell::ColouredLantern(ORANGE));
    }
    // the thermal: sparks winding up between the walls
    if (4..=WALL_TOP).contains(&h) {
        let turn = h as f32 * 0.9;
        let (sa, sc) = (
            (1.5 * turn.cos()).round() as i32,
            (1.5 * turn.sin()).round() as i32,
        );
        if (a, c) == (sa, sc) && h % 2 == 0 {
            return Some(Cell::StainedGlass(YELLOW));
        }
    }
    // the crown: a ring of gold, spikes of crystal round a great crystal
    const CROWN: i32 = 17;
    let r = ((a * a + c * c) as f32).sqrt();
    if h == CROWN && (r - 4.5).abs() <= 0.6 {
        return Some(Cell::Concrete(YELLOW));
    }
    let spike = (a == 0 || c == 0 || a.abs() == c.abs()) && (r - 4.5).abs() <= 0.6;
    if spike && (CROWN + 1..=CROWN + 3).contains(&h) {
        let tall = a == 0 || c == 0;
        return (h < CROWN + 3 || tall).then_some(Cell::Glowcrystal);
    }
    // the great crystal, a point up and a point down
    let height = (h - 23).abs() as f32;
    if height <= 7.0 && r <= 2.4 * (1.0 - height / 7.5) {
        return Some(if r < 1.0 {
            Cell::Glowcrystal
        } else {
            Cell::StainedGlass(YELLOW)
        });
    }
    // the lightning leaping off it, zigzags of yellow
    const BOLT: [(i32, i32); 6] = [(3, 22), (4, 23), (5, 22), (6, 23), (7, 24), (8, 23)];
    for side in [-1, 1] {
        if BOLT.contains(&(c * side, h)) && a == side {
            return Some(Cell::Concrete(YELLOW));
        }
    }
    None
}

/// The Red Line: a loop of red track standing across the way, chequered in white, and the gates
/// of the race spanning it like the spokes of a wheel, a light at the tip of each, `(a, c)` from
/// the foot of the loop.
fn redline(a: i32, c: i32, h: i32) -> Option<Cell> {
    const CENTRE: f32 = 15.0;
    const RADIUS: f32 = 9.5;
    const GATES: usize = 6;
    let (dc, dh) = (c as f32, h as f32 - CENTRE);
    let r = (dc * dc + dh * dh).sqrt();
    let angle = dh.atan2(dc).to_degrees().rem_euclid(360.0);
    // the track, two blocks deep along the way
    if (2..=3).contains(&a) && (r - RADIUS).abs() <= 0.55 {
        let chequer = (angle / 12.0) as i32 % 2 == 0 && a == 2;
        return Some(if chequer {
            Cell::Concrete(WHITE)
        } else {
            Cell::Concrete(RED)
        });
    }
    // the gates: two posts across the track from its edges inward, and a bar between them
    let gate = (0..GATES).find(|&k| {
        let at = 360.0 / GATES as f32 * k as f32 + 30.0;
        let off = (angle - at + 180.0).rem_euclid(360.0) - 180.0;
        off.abs() * r.to_radians() <= 0.6
    });
    if gate.is_some() && (RADIUS - 3.5..RADIUS - 0.4).contains(&r) {
        return match a {
            0 | 5 => Some(Cell::Concrete(RED)),
            1..=4 if r < RADIUS - 2.8 => Some(if a == 1 || a == 4 {
                Cell::Concrete(RED)
            } else {
                Cell::Glowcrystal
            }),
            _ => None,
        };
    }
    None
}

/// Vertigo: a cube floating high, its edges of purple and its faces of stained glass, a shard of
/// crystal standing out of each of its faces, each fallen its own way, `(a, c)` from under its
/// centre.
fn vertigo(a: i32, c: i32, h: i32) -> Option<Cell> {
    const HALF: i32 = 4;
    const CENTRE: (i32, i32, i32) = (1, 0, 23);
    let (x, y, z) = (a - CENTRE.0, h - CENTRE.2, c - CENTRE.1);
    let (u, v, w) = (x.abs(), y.abs(), z.abs());
    if u.max(v).max(w) <= HALF {
        let edges = [u, v, w].iter().filter(|&&d| d == HALF).count();
        return match edges {
            0 => None,
            1 => Some(if (x + y + z).rem_euclid(2) == 0 {
                Cell::StainedGlass(MAGENTA)
            } else {
                Cell::StainedGlass(PURPLE)
            }),
            _ => Some(Cell::Concrete(PURPLE)),
        };
    }
    // a shard out of each face: (the way out of it, and the two across)
    let shard = |out: i32, s: i32, t: i32| {
        let length = out - HALF;
        (1..=3).contains(&length) && s.abs() + t.abs() <= 3 - length
    };
    let shards = [
        (y, x, z),
        (-y, x, z),
        (x, y, z),
        (-x, y, z),
        (z, x, y),
        (-z, x, y),
    ];
    if shards.iter().any(|&(out, s, t)| shard(out, s, t)) {
        return Some(if u.max(v).max(w) == HALF + 1 {
            Cell::StainedGlass(MAGENTA)
        } else {
            Cell::Glowcrystal
        });
    }
    None
}

/// The radius of the octagon of The Pit's shaft, from its middle to its sides, how high its
/// tower of glass stands over the islet, and how deep it goes into it.
const PIT_RADIUS: f32 = 4.5;
const PIT_TOWER: i32 = 22;
const PIT_DEPTH: i32 = 14;

/// How far out the cell `(a, c)` is in the octagon of The Pit, from its middle: under
/// `PIT_RADIUS` inside.
fn octagon(a: i32, c: i32) -> f32 {
    let (a, c) = ((a - 1) as f32, c as f32);
    a.abs()
        .max(c.abs())
        .max((a.abs() + c.abs()) * std::f32::consts::FRAC_1_SQRT_2)
}

/// Whether the cell `(a, c)` is on a corner of the octagon of The Pit.
fn octagon_corner(a: i32, c: i32) -> bool {
    let (a, c) = ((a - 1) as f32, c as f32);
    let side = PIT_RADIUS * (std::f32::consts::PI / 8.0).tan();
    let near =
        |p: f32, q: f32| (p.abs() - PIT_RADIUS).abs() <= 0.6 && (q.abs() - side).abs() <= 0.6;
    near(a, c) || near(c, a)
}

/// The Pit: its shaft rises out of the islet as a tower of glass on eight sides, banded with
/// the strata of its glass and lit inside by embers, its corners of brown stone, an opening
/// toward the Heart and the ember ceiling floating over its top, `(a, c)` from beside its middle.
fn pit_tower(a: i32, c: i32, h: i32) -> Option<Cell> {
    let out = octagon(a, c);
    // the ceiling of embers drifting down over it
    if (PIT_TOWER + 2..=PIT_TOWER + 6).contains(&h) && out <= PIT_RADIUS - 1.0 {
        let roll = hash(a, c, (h as u32).wrapping_add(90)) % 9;
        return match roll {
            0 => Some(Cell::ColouredLantern(ORANGE)),
            1 if h > PIT_TOWER + 3 => Some(Cell::Concrete(RED)),
            2 if h == PIT_TOWER + 2 => Some(Cell::Concrete(ORANGE)),
            _ => None,
        };
    }
    if !(1..=PIT_TOWER).contains(&h) || out > PIT_RADIUS {
        return None;
    }
    if out <= PIT_RADIUS - 1.0 {
        // embers floating in the shaft
        let ember = (a - 1, c) == (0, 0) && h % 4 == 3;
        return ember.then_some(Cell::ColouredLantern(ORANGE));
    }
    // the opening toward the Heart
    if a < 1 && c.abs() <= 1 && h <= 3 {
        return None;
    }
    if octagon_corner(a, c) || h == PIT_TOWER {
        return Some(Cell::Concrete(BROWN));
    }
    Some(if h % 5 == 0 {
        Cell::StainedGlass(ORANGE)
    } else {
        Cell::StainedGlass(WHITE)
    })
}

/// The floor of The Pit's tower: glass over its shaft, a rim of brown stone round it.
fn pit_floor(a: i32, c: i32) -> Option<Cell> {
    let out = octagon(a, c);
    if out <= PIT_RADIUS - 1.0 {
        Some(Cell::StainedGlass(LIGHT_BLUE))
    } else if out <= PIT_RADIUS + 1.0 {
        Some(Cell::Concrete(BROWN))
    } else {
        None
    }
}

/// The shaft of The Pit under its floor of glass (`h < 0`): a well of stone banded with glass,
/// studded with embers, down to a floor of glowing crystal.
fn pit_shaft(a: i32, c: i32, h: i32) -> Option<Cell> {
    let out = octagon(a, c);
    if h >= 0 || out > PIT_RADIUS || h < -PIT_DEPTH - 1 {
        return None;
    }
    if h == -PIT_DEPTH - 1 {
        return Some(Cell::Limestone);
    }
    if h == -PIT_DEPTH {
        return Some(if out <= PIT_RADIUS - 1.0 && (a + c).rem_euclid(2) == 0 {
            Cell::Glowcrystal
        } else {
            Cell::Concrete(ORANGE)
        });
    }
    if out <= PIT_RADIUS - 1.0 {
        return Some(Cell::Keep);
    }
    Some(if h % 4 == -2 {
        Cell::StainedGlass(ORANGE)
    } else if hash(a, c, (h as u32).wrapping_add(91)).is_multiple_of(5) {
        Cell::ColouredLantern(ORANGE)
    } else {
        Cell::Limestone
    })
}
