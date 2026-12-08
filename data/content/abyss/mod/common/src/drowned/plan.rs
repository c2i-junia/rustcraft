//! The caves' plan: les Yeux, the stations (chambers, most with a bell) strung on routes down to
//! the cathedral and on to the last bell, the tunnels between them, the dead ends, the
//! cathedral's spires and stalactites, and the dry passage to the hall's door.

use std::f32::consts::{PI, TAU};

use super::{
    Bell, Blob, Cone, DrownedLayout, DrownedPlan, Eye, Form, Path, Prim, Raise, Zone, AMBER_REACH,
    NEAR, SHELL, TOP, WOBBLE,
};
use crate::lagoon::TALUS_Y;
use crate::site::draw;
use crate::{
    hall_door, wall_radius, window_centre, Material, Shape, Site, FLOOR_Y, HALL_RADIUS, SLAB_TOP,
};

/// The most a blob's outline wobbles out of its radius, in shares of it.
pub(crate) const WOBBLE_MOST: f32 = 0.2;
/// The most swimming a leg between two bells is planned for, told from the plan (`leg`): under
/// the 40 the tests hold the way to, and the 45 the air lasts (15 s at 3 blocks/s).
const MAX_LEG: f32 = 27.0;
/// The least gap between two stations of a route, and their radius at most.
const STATION_GAP: f32 = 10.0;
const STATION_R: (f32, f32) = (7.0, 12.5);
/// What a bell station adds to a leg's swim: the dive from its water line to its tunnels.
const STATION_REACH: f32 = 4.0;
/// How many times a station steps 3 blocks away from a blob it meets before it shares its water
/// line.
const STEPS_AWAY: usize = 6;
/// How much longer than the straight line a tunnel's swim is planned for (its winding).
const WINDING: f32 = 1.2;
/// The tunnels' radius at least and at most, and the step between their beads.
const TUNNEL: (f32, f32) = (2.5, 3.4);
const BEAD_STEP: f32 = 1.0;
/// How far from la Fenêtre's centre the caves keep, but the passage (`HALL_RADIUS` + 1): the
/// hall's dome, its skin and a margin.
const HALL_CLEAR: f32 = HALL_RADIUS as f32 + 8.0;
/// Les Yeux: how far from the centre column, their hole's radius, how far apart their aprons
/// keep, and how many candidates are drawn for them.
const EYE_R: (f32, f32) = (90.0, 215.0);
/// How far from the cathedral les Yeux are, and how far apart round it.
const EYE_FROM_CATHEDRAL: (f32, f32) = (85.0, 175.0);
const EYES_ROUND: [f32; 3] = [0.85, 0.6, 0.4];
/// The step of the grid of the spots an eye may open at.
const SPOT_STEP: f32 = 7.0;
const EYE_RADIUS: (f32, f32) = (7.0, 14.0);
const EYES_APART: f32 = 24.0;
/// The plunge pool's radius at most (`lagoon`), and the margin from it.
const POOL_MOST: f32 = 48.0;
/// The Lagoon's talus rises over `TALUS` inside the wall: les Yeux keep off all but its foot.
const TALUS: f32 = 45.0;
const TALUS_SHARE: f32 = 0.35;
/// The eye's chamber: its centre's height, its height over and under it.
const EYE_CHAMBER_Y: f32 = -284.0;
const EYE_CHAMBER_UP: f32 = 10.0;
const EYE_CHAMBER_DOWN: f32 = 9.0;
/// The cathedral: its centre's height, its radius at least, its height over and under its
/// centre, its water line over its centre, and its tunnels' height under the line.
const CATHEDRAL_Y: f32 = -306.0;
const CATHEDRAL_R: (f32, f32) = (28.0, 32.0);
const CATHEDRAL_UP: f32 = 24.0;
const CATHEDRAL_DOWN: f32 = 22.0;
const CATHEDRAL_LINE: i32 = 6;
const CATHEDRAL_PORT: f32 = 9.0;
/// The cathedral's distance from the last bell, and from the centre column.
const CATHEDRAL_FROM_LAST: (f32, f32) = (112.0, 180.0);
const CATHEDRAL_FROM_CENTRE: (f32, f32) = (60.0, 160.0);
/// How many centres are drawn for the cathedral at most.
const CATHEDRAL_DRAWS: usize = 200;
/// The last bell: its centre's height, its radius, its distance from the hall's door.
const LAST_Y: f32 = -356.0;
const LAST_R: f32 = 12.5;
const LAST_FROM_DOOR: f32 = 100.0;
/// The dry passage's last run, straight in along the door's line.
const DOOR_RUN: f32 = 12.0;
/// The draws of the caves, clear of the others' (the rivers' from 20 000, the needles' from
/// 100 000, ...).
const DRAWS: u64 = 0x4452_0000_0000;

/// Numbers drawn from the site, one after the other.
struct Dice {
    site: Site,
    n: u64,
}

impl Dice {
    fn unit(&mut self) -> f32 {
        self.n += 1;
        (draw(&self.site, DRAWS + self.n) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + self.unit() * (hi - lo)
    }

    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    fn wobble(&mut self, amplitude: f32) -> [f32; WOBBLE] {
        std::array::from_fn(|_| self.signed() * amplitude)
    }
}

/// A station of a route: its centre (the main blob's), its radius, the height its tunnels leave
/// at, its water line (`i32::MAX` if none), how much it adds to a leg's swim from or to its air
/// (down from its line to its tunnels and a tunnel's radius), and the forms of its blobs.
#[derive(Clone, Debug)]
struct Station {
    c: [f32; 3],
    r: f32,
    port: f32,
    wl: i32,
    reach: f32,
    blobs: Vec<usize>,
}

/// The plan being drawn.
struct Planner<'a> {
    shape: &'a Shape,
    dice: Dice,
    prims: Vec<Prim>,
    cones: Vec<Cone>,
    bells: Vec<Bell>,
    stations: Vec<Station>,
    dead_ends: Vec<([f32; 3], f32)>,
    window: (f32, f32),
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// The swim of a leg from the air of `a` to that of `b`, told from the plan.
fn leg(a: &Station, b: &Station) -> f32 {
    let gap = (flat(a.c, b.c) - a.r - b.r).max(0.0);
    WINDING * gap.hypot(b.port - a.port) + a.reach + b.reach
}

impl Planner<'_> {
    fn site(&self) -> Site {
        self.shape.site
    }

    /// Adds a form, its box from its reach.
    fn push(&mut self, form: Form, wl: i32, zone: Zone) -> usize {
        let (x0, z0, x1, z1) = match &form {
            Form::Blob(b) => {
                let r = b.r * (1.0 + WOBBLE_MOST) + SHELL;
                (b.c[0] - r, b.c[2] - r, b.c[0] + r, b.c[2] + r)
            }
            Form::Bead { c, r } => (
                c[0] - r - SHELL,
                c[2] - r - SHELL,
                c[0] + r + SHELL,
                c[2] + r + SHELL,
            ),
            Form::Path(p) => {
                let m = p.half + SHELL;
                let xs = p.points.iter().map(|q| q.0);
                let zs = p.points.iter().map(|q| q.1);
                (
                    xs.clone().fold(f32::MAX, f32::min) - m,
                    zs.clone().fold(f32::MAX, f32::min) - m,
                    xs.fold(f32::MIN, f32::max) + m,
                    zs.fold(f32::MIN, f32::max) + m,
                )
            }
        };
        self.prims.push(Prim {
            form,
            wl,
            zone,
            amber: i32::MIN,
            min: (x0.floor() as i32, z0.floor() as i32),
            max: (x1.ceil() as i32, z1.ceil() as i32),
        });
        self.prims.len() - 1
    }

    /// A blob drawn round `c`, of radius `r`, `up` and `down`, its floor `floor` under its
    /// centre, wobbling by `wobble`.
    fn blob(
        &mut self,
        c: [f32; 3],
        r: f32,
        (up, down): (f32, f32),
        floor: f32,
        wobble: f32,
    ) -> Blob {
        Blob {
            c,
            r,
            wobble: self.dice.wobble(wobble),
            turn: self.dice.unit() * TAU,
            up,
            down,
            floor: c[1] - floor,
            bumps: 1.6,
            raise: None,
            cap: TOP as f32,
        }
    }

    /// Adds a blob of a bell of water line `wl`, and the bell.
    fn bell_blob(&mut self, b: Blob, wl: i32) -> usize {
        // (none when the water line is over its top: all water, it adds no air)
        if (b.c[1] + b.up).min(b.cap).floor() as i32 > wl {
            self.bells.push(super::Bell {
                x: b.c[0],
                z: b.c[2],
                r: b.r * (1.0 + WOBBLE_MOST),
                wl,
            });
        }
        self.push(Form::Blob(b), wl, Zone::Way)
    }

    /// The water line (`i32::MAX` for all water) and centre of a blob among the first `among`
    /// forms that meets `b` (within 2) with a water line other than `wl`: blobs that meet share
    /// their water line, or the air of one would lie beside the other's water.
    fn met_blob(&self, b: &Blob, among: usize, wl: i32) -> Option<(i32, [f32; 3])> {
        self.prims[..among].iter().find_map(|p| match &p.form {
            Form::Blob(o) if p.wl != wl => {
                let widest = |b: &Blob| b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
                let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                let rows =
                    o.c[1] - o.down - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < o.c[1] + o.up;
                (apart < 0.0 && rows).then_some((p.wl, o.c))
            }
            _ => None,
        })
    }

    /// Whether `(x, z)` at `margin` keeps clear of the hall.
    fn clear_of_hall(&self, x: f32, z: f32, margin: f32) -> bool {
        (x - self.window.0).hypot(z - self.window.1) >= HALL_CLEAR + margin
    }

    /// Where an eye may open: on a grid of `SPOT_STEP`, jittered, each with its radius drawn,
    /// in the Lagoon's floor clear of the plunge pool, the talus, the needles and the islands,
    /// the basins, the rivers' curtains, the aerial roots and the hall; in a drawn order.
    fn eye_spots(&mut self) -> Vec<Eye> {
        let shape = self.shape;
        let site = self.site();
        let (sx, sz) = (site.x as f32, site.z as f32);
        let mut spots: Vec<(u64, Eye)> = Vec::new();
        let cells = (EYE_R.1 / SPOT_STEP).ceil() as i32;
        for i in -cells..=cells {
            for j in -cells..=cells {
                let x = sx + (i as f32 + self.dice.signed() * 0.4) * SPOT_STEP;
                let z = sz + (j as f32 + self.dice.signed() * 0.4) * SPOT_STEP;
                let drawn = self.dice.range(EYE_RADIUS);
                let wobble = self.dice.wobble(WOBBLE_MOST * 0.8);
                let order = draw(&site, DRAWS ^ 0x5EED ^ ((i as u64) << 32 | j as u32 as u64));
                let (r, angle) = ((x - sx).hypot(z - sz), (z - sz).atan2(x - sx));
                if !(EYE_R.0..=EYE_R.1).contains(&r) || !self.clear_of_hall(x, z, 20.0) {
                    continue;
                }
                let wall = wall_radius(shape, TALUS_Y, angle);
                // the drawn radius, else the least
                let fits = |radius: f32| {
                    let outer = Eye {
                        x,
                        z,
                        r: radius,
                        wobble,
                    }
                    .outer();
                    // the needles, and the islands (short ones on the floor)
                    let needles = shape.needles.plans.iter().any(|p| {
                        let (ax, az) = p.axis(FLOOR_Y + 1);
                        (x - ax).hypot(z - az) < p.most(FLOOR_Y + 1) + outer + 2.0
                    });
                    let curtains = shape.rivers.plans.iter().any(|p| {
                        let (c, a) = (p.river.curtain, p.river.angle);
                        let (cx, cz) = (sx + c * a.cos(), sz + c * a.sin());
                        (x - cx).hypot(z - cz) < outer + p.half + 12.0
                    });
                    r - outer >= POOL_MOST + 4.0
                        && r + outer <= wall - TALUS * TALUS_SHARE
                        && !needles
                        && !curtains
                        && !crate::basins::near(shape, (x, z), (FLOOR_Y, FLOOR_Y + 40), outer + 4.0)
                        && !crate::roots::near_aerial(shape, (x, z), outer + 4.0)
                };
                let Some(radius) = [drawn, EYE_RADIUS.0].into_iter().find(|&r| fits(r)) else {
                    continue;
                };
                let eye = Eye {
                    x,
                    z,
                    r: radius,
                    wobble,
                };
                spots.push((order, eye));
            }
        }
        spots.sort_by_key(|s| s.0);
        spots.into_iter().map(|s| s.1).collect()
    }

    /// Les Yeux round the cathedral at `k`, of the `spots`: far enough for their routes down to
    /// it, apart round it from each other and from the route to the last bell (so that the
    /// routes do not cross), and apart from each other.
    fn eyes(spots: &[Eye], k: (f32, f32), last: (f32, f32)) -> Vec<Eye> {
        let mut eyes: Vec<Eye> = Vec::new();
        for apart in EYES_ROUND {
            for spot in spots {
                if eyes.len() == 3 {
                    return eyes;
                }
                let (x, z) = (spot.x, spot.z);
                let from_k = (x - k.0).hypot(z - k.1);
                let round = (z - k.1).atan2(x - k.0);
                let crowded = eyes
                    .iter()
                    .map(|e| (e.x, e.z))
                    .chain([last])
                    .any(|(ox, oz)| {
                        let other = (oz - k.1).atan2(ox - k.0);
                        let turn = (round - other).rem_euclid(TAU);
                        turn.min(TAU - turn) < apart
                    });
                if crowded
                    || !(EYE_FROM_CATHEDRAL.0..=EYE_FROM_CATHEDRAL.1).contains(&from_k)
                    || eyes
                        .iter()
                        .any(|e| (x - e.x).hypot(z - e.z) < spot.outer() + e.outer() + EYES_APART)
                {
                    continue;
                }
                eyes.push(spot.clone());
            }
        }
        eyes
    }

    /// The cathedral's centre and les Yeux round it: a centre drawn round the side away from
    /// the hall (all round if not), far enough from the last bell for the route down to it, clear
    /// of the hall, until three eyes fit round it.
    fn cathedral_and_eyes(
        &mut self,
        away: f32,
        last: (f32, f32),
        radius: f32,
    ) -> ((f32, f32), Vec<Eye>) {
        let site = self.site();
        let (sx, sz) = (site.x as f32, site.z as f32);
        let spots = self.eye_spots();
        let mut best: Option<((f32, f32), Vec<Eye>)> = None;
        for k in 0..CATHEDRAL_DRAWS {
            let spread = if k < CATHEDRAL_DRAWS / 2 {
                0.75 * PI
            } else {
                PI
            };
            let angle = away + self.dice.signed() * spread;
            let r = self.dice.range(CATHEDRAL_FROM_CENTRE);
            let (x, z) = (sx + r * angle.cos(), sz + r * angle.sin());
            let from_last = (x - last.0).hypot(z - last.1);
            if !(CATHEDRAL_FROM_LAST.0..=CATHEDRAL_FROM_LAST.1).contains(&from_last)
                || !self.clear_of_hall(x, z, radius * 1.3)
            {
                continue;
            }
            let eyes = Self::eyes(&spots, (x, z), last);
            if eyes.len() == 3 {
                return ((x, z), eyes);
            }
            if best.as_ref().is_none_or(|(_, b)| eyes.len() > b.len()) {
                best = Some(((x, z), eyes));
            }
        }
        best.unwrap_or(((sx, sz - 120.0), Vec::new()))
    }

    /// The station under an eye: a water chamber whose ceiling the eye's shaft opens into on one
    /// side, and on its other side (toward `toward`) a dome of air, the bell; then the shaft,
    /// disc by disc from the Lagoon's floor, leaning and narrowing.
    fn eye_station(&mut self, eye: &Eye, toward: (f32, f32)) -> Station {
        let (dx, dz) = (toward.0 - eye.x, toward.1 - eye.z);
        let long = dx.hypot(dz).max(1.0);
        let (ux, uz) = (dx / long, dz / long);
        let r = (eye.r + 3.0).clamp(13.0, 16.0);
        let lean = self.dice.range((2.0, 6.0));
        let cy = EYE_CHAMBER_Y + self.dice.range((-1.0, 1.0)).round();
        let c = [
            eye.x + ux * (0.55 * r + lean),
            cy,
            eye.z + uz * (0.55 * r + lean),
        ];
        let mut chamber = self.blob(c, r, (EYE_CHAMBER_UP, EYE_CHAMBER_DOWN), 7.0, 0.12);
        let wl = (cy + EYE_CHAMBER_UP) as i32;
        chamber.cap = wl as f32;
        let main = self.push(Form::Blob(chamber), i32::MAX, Zone::Way);
        // the bell over its far side
        let rb = 0.36 * r;
        let dome = [c[0] + ux * 0.5 * r, wl as f32 - 1.0, c[2] + uz * 0.5 * r];
        let dome = self.blob(dome, rb, (8.0, 6.0), 6.0, 0.06);
        let bell = self.bell_blob(dome, wl);
        // the shaft, from the hole down into the chamber's ceiling on the near side
        let bottom = (c[0] - ux * 0.55 * r, c[2] - uz * 0.55 * r);
        let low = 0.3 * r;
        let (side_x, side_z) = (-uz, ux);
        let bow = self.dice.signed() * 3.0;
        let twist = self.dice.signed() * 0.05;
        let waist = self.dice.range((0.12, 0.3));
        let phase = self.dice.unit() * TAU;
        let rows = FLOOR_Y - 1 - (wl - 3);
        for k in 0..=rows {
            let y = FLOOR_Y - 1 - k;
            let t = k as f32 / rows as f32;
            let eased = t * t * (3.0 - 2.0 * t);
            let along = bow * (PI * t).sin();
            let cx = eye.x + (bottom.0 - eye.x) * eased + side_x * along;
            let cz = eye.z + (bottom.1 - eye.z) * eased + side_z * along;
            let mut radius = eye.r + (low - eye.r) * eased;
            radius *= 1.0 - waist * (PI * t).sin() + 0.06 * (TAU * 1.5 * t + phase).sin();
            // the disc at the floor is the hole's own outline
            let wobble = if k == 0 {
                eye.wobble
            } else {
                eye.wobble.map(|w| w * (1.0 - 0.6 * t))
            };
            let disc = Blob {
                c: [cx, y as f32, cz],
                r: if k == 0 { eye.r } else { radius.max(low) },
                wobble,
                turn: twist * k as f32,
                up: 0.5,
                down: 0.5,
                floor: f32::MIN,
                bumps: 0.0,
                raise: None,
                cap: f32::MAX,
            };
            self.push(Form::Blob(disc), i32::MAX, Zone::Eye);
        }
        Station {
            c: [c[0] + ux * 0.3 * r, cy, c[2] + uz * 0.3 * r],
            r: 0.85 * r,
            port: cy + 2.0,
            wl,
            reach: wl as f32 - cy - 2.0,
            blobs: vec![main, bell],
        }
    }

    /// A bell chamber round `(x, port, z)`: a blob with a lobe at times, its upper part air over
    /// its water line.
    fn station(&mut self, x: f32, port: f32, z: f32, r: f32) -> Station {
        let cy = port.round() + 2.0;
        let up = self.dice.range((8.0, 10.5));
        let mut main = self.blob([x, cy, z], r, (up, 7.0), 5.0, WOBBLE_MOST);
        // one that meets a bell already there (the cathedral's lobes, a neighbour's) steps away
        // from it, or else shares its water line
        let before = self.prims.len();
        let mut wl = cy as i32 + 2;
        for step in 0..=STEPS_AWAY {
            let Some((met, o)) = self.met_blob(&main, before, wl) else {
                break;
            };
            if step == STEPS_AWAY {
                // the bell meets it at its water line, its port under it as ever
                if met != i32::MAX {
                    main.c[1] = (met - 2) as f32;
                    main.floor = main.c[1] - 5.0;
                }
                wl = met;
                break;
            }
            let (dx, dz) = (main.c[0] - o[0], main.c[2] - o[2]);
            let long = dx.hypot(dz).max(1e-3);
            main.c[0] += 3.0 * dx / long;
            main.c[2] += 3.0 * dz / long;
        }
        let [x, cy, z] = main.c;
        let mut blobs = vec![self.bell_blob(main, wl)];
        if self.dice.unit() < 0.6 {
            let a = self.dice.unit() * TAU;
            let rl = r * self.dice.range((0.5, 0.7));
            let off = r * 0.65;
            let lobe = [
                x + off * a.cos(),
                cy + self.dice.signed().round(),
                z + off * a.sin(),
            ];
            let up = self.dice.range((6.0, 9.0));
            let lobe = self.blob(lobe, rl, (up, 6.0), 4.0, WOBBLE_MOST);
            if self.met_blob(&lobe, before, wl).is_none() {
                blobs.push(self.bell_blob(lobe, wl));
            }
        }
        Station {
            c: [x, cy, z],
            r,
            port: cy - 2.0,
            wl,
            reach: STATION_REACH,
            blobs,
        }
    }

    /// A tunnel from `a` to `b`: beads along a line bowing sideways and up or down, its radius
    /// swelling and narrowing.
    fn tunnel(&mut self, a: [f32; 3], b: [f32; 3], zone: Zone) {
        let long = (b[0] - a[0]).hypot(b[2] - a[2]).hypot(b[1] - a[1]).max(1.0);
        let (fx, fz) = (b[0] - a[0], b[2] - a[2]);
        let flat = fx.hypot(fz).max(1e-3);
        let (sx, sz) = (-fz / flat, fx / flat);
        let scale = (long / 30.0).min(1.0);
        let bow = self.dice.signed() * 6.0 * scale;
        let waves = if self.dice.unit() < 0.5 { 1.0 } else { 2.0 };
        let rise = self.dice.signed() * 2.5 * scale;
        let r0 = self.dice.range(TUNNEL);
        let swell = self.dice.range((0.0, 1.2));
        let phase = self.dice.unit() * TAU;
        let samples = (long * 4.0).ceil() as usize;
        let mut last: Option<[f32; 3]> = None;
        for i in 0..=samples {
            let t = i as f32 / samples as f32;
            let side = bow * (PI * waves * t).sin();
            let p = [
                a[0] + t * (b[0] - a[0]) + sx * side,
                a[1] + t * (b[1] - a[1]) + rise * (PI * t).sin(),
                a[2] + t * (b[2] - a[2]) + sz * side,
            ];
            if last.is_some_and(|q| (p[0] - q[0]).hypot(p[2] - q[2]).hypot(p[1] - q[1]) < BEAD_STEP)
                && i != samples
            {
                continue;
            }
            last = Some(p);
            let r = (r0 + swell * (TAU * 1.3 * t + phase).sin()).max(TUNNEL.0);
            self.push(Form::Bead { c: p, r }, i32::MAX, zone);
        }
    }

    /// The route from `a` to `b`: as few bell chambers between them as keep every leg within
    /// `MAX_LEG`, bowing to either side, and the tunnels; the stations, `a` and `b` included.
    fn route(&mut self, a: &Station, b: &Station) -> Vec<Station> {
        let (dx, dz) = (b.c[0] - a.c[0], b.c[2] - a.c[2]);
        let long = dx.hypot(dz).max(1.0);
        let (ux, uz) = (dx / long, dz / long);
        // the fewest stations, evenly spaced on the line, each as wide as its room allows
        let room = long - a.r - b.r;
        let nominal = |n: usize| {
            let r = ((room - STATION_GAP * (n + 1) as f32) / (2 * n).max(1) as f32)
                .clamp(STATION_R.0, STATION_R.1);
            let mut stations = vec![a.clone()];
            for i in 1..=n {
                let t = i as f32 / (n + 1) as f32;
                let port = a.port + (b.port - a.port) * t;
                let along = a.r + r + (room - 2.0 * r * n as f32) * t + 2.0 * r * (i - 1) as f32;
                stations.push(Station {
                    c: [a.c[0] + ux * along, port + 2.0, a.c[2] + uz * along],
                    r,
                    port,
                    wl: 0,
                    reach: STATION_REACH,
                    blobs: Vec::new(),
                });
            }
            stations.push(b.clone());
            stations
        };
        let planned = (0..8)
            .map(nominal)
            .find(|s| s.windows(2).all(|w| leg(&w[0], &w[1]) <= MAX_LEG))
            .unwrap_or_else(|| nominal(8));
        let mut chain = vec![a.clone()];
        let sign = if self.dice.unit() < 0.5 { -1.0 } else { 1.0 };
        let n = planned.len() - 2;
        for (i, s) in planned[1..=n].iter().enumerate() {
            let side = sign * if i % 2 == 0 { 1.0 } else { -1.0 } * self.dice.range((1.0, 5.0));
            let r = s.r * self.dice.range((0.85, 1.0));
            let station = self.station(s.c[0] - uz * side, s.port, s.c[2] + ux * side, r);
            chain.push(station);
        }
        chain.push(b.clone());
        for w in chain.windows(2) {
            let (p, q) = (&w[0], &w[1]);
            let (dx, dz) = (q.c[0] - p.c[0], q.c[2] - p.c[2]);
            let long = dx.hypot(dz).max(1.0);
            let (ux, uz) = (dx / long, dz / long);
            // the tunnel runs at the lower port, from a sump under the higher station: going
            // down there, inside the higher one, it keeps clear of the lower one's air
            let low = p.port.min(q.port);
            let from = [p.c[0] + ux * 0.25 * p.r, low, p.c[2] + uz * 0.25 * p.r];
            let to = [q.c[0] - ux * 0.25 * q.r, low, q.c[2] - uz * 0.25 * q.r];
            for (end, port) in [(from, p.port), (to, q.port)] {
                if port > low + 1.0 {
                    self.tunnel([end[0], port, end[2]], end, Zone::Way);
                }
            }
            self.tunnel(from, to, Zone::Way);
        }
        chain
    }

    /// A dead end off `station`, to one side of `along`: a short tunnel down to a grotto of
    /// violet crystals, where it keeps clear of every other form.
    fn dead_end(&mut self, station: &Station, along: (f32, f32)) {
        let side = if self.dice.unit() < 0.5 { 1.0 } else { -1.0 };
        let turn = self.dice.signed() * 0.5;
        let (ax, az) = (-along.1 * side, along.0 * side);
        let (ux, uz) = (
            ax * turn.cos() - az * turn.sin(),
            ax * turn.sin() + az * turn.cos(),
        );
        let rg = self.dice.range((5.0, 7.0));
        let long = self.dice.range((6.0, 10.0));
        let out = station.r + long + rg;
        let c = [
            station.c[0] + ux * out,
            station.port - self.dice.range((2.0, 5.0)),
            station.c[2] + uz * out,
        ];
        let from = [
            station.c[0] + ux * 0.5 * station.r,
            station.port,
            station.c[2] + uz * 0.5 * station.r,
        ];
        let own = &station.blobs;
        // (the station's own tunnels, where they leave it, are passed over: the dead end's
        // tunnel is looked at from the station's wall out)
        let wall = [
            station.c[0] + ux * (station.r + 2.0),
            station.port,
            station.c[2] + uz * (station.r + 2.0),
        ];
        let clear = self.clear_of_hall(c[0], c[2], rg + 6.0)
            && (c[0] - self.site().x as f32).hypot(c[2] - self.site().z as f32) < 280.0
            && self.prims.iter().enumerate().all(|(i, p)| {
                if own.contains(&i) {
                    return true;
                }
                if let Form::Bead { c: pc, .. } = &p.form {
                    if flat(*pc, station.c) < station.r + 1.0 {
                        return true;
                    }
                }
                let (pc, pr, up, down) = match &p.form {
                    Form::Blob(b) => (b.c, b.r * (1.0 + WOBBLE_MOST), b.up, b.down),
                    Form::Bead { c, r } => (*c, *r, *r, *r),
                    // the dry passage: far from it along x and z, the tunnel and the grotto
                    Form::Path(path) => {
                        return (0..=8).all(|k| {
                            let t = k as f32 / 8.0;
                            let (x, z) = (
                                wall[0] + t * (c[0] - wall[0]),
                                wall[2] + t * (c[2] - wall[2]),
                            );
                            let room = if k == 8 { rg } else { TUNNEL.1 };
                            path.nearest(x, z).1 > room + 10.0
                        });
                    }
                };
                // apart along x and z, or along y
                let gap = flat(pc, c) - pr - rg;
                let below = c[1] - 5.0 - (pc[1] + up);
                let above = (pc[1] - down) - (c[1] + 5.0);
                let path = dist_to_segment(pc, wall, c) - pr - TUNNEL.1;
                (gap > 8.0 || below > 6.0 || above > 6.0)
                    && (path > 6.0 || below > 6.0 || above > 6.0)
            });
        if !clear {
            return;
        }
        self.tunnel(from, c, Zone::DeadEnd);
        let grotto = self.blob(c, rg, (5.0, 5.0), 3.5, WOBBLE_MOST);
        self.push(Form::Blob(grotto), i32::MAX, Zone::DeadEnd);
        self.dead_ends.push((c, rg));
    }

    /// The cathedral round `(x, z)`: a hall of radius `r` and three lobes round it, all of them
    /// a bell over a lake, an island in it, crystal spires rising out of the water, stalactites
    /// over it.
    fn cathedral(&mut self, x: f32, z: f32, r: f32) -> Station {
        let cy = CATHEDRAL_Y;
        let wl = cy as i32 + CATHEDRAL_LINE;
        let island_a = self.dice.unit() * TAU;
        let island = Raise {
            x: x + 0.35 * r * island_a.cos(),
            z: z + 0.35 * r * island_a.sin(),
            r: self.dice.range((8.0, 11.0)),
            flat: 0.35,
            top: wl as f32 + 2.0,
        };
        let mut main = self.blob([x, cy, z], r, (CATHEDRAL_UP, CATHEDRAL_DOWN), 19.0, 0.14);
        main.bumps = 2.5;
        main.raise = Some(island);
        let mut blobs = vec![self.bell_blob(main, wl)];
        for k in 0..3 {
            let a = island_a + PI * (0.55 + 0.45 * k as f32) + self.dice.signed() * 0.3;
            let rl = r * self.dice.range((0.42, 0.55));
            let off = r * self.dice.range((0.62, 0.75));
            let c = [
                x + off * a.cos(),
                cy - 2.0 + self.dice.signed() * 2.0,
                z + off * a.sin(),
            ];
            let up = self.dice.range((14.0, 18.0));
            let mut lobe = self.blob(c, rl, (up, 16.0), 14.0, WOBBLE_MOST);
            lobe.bumps = 2.0;
            lobe.raise = Some(island);
            blobs.push(self.bell_blob(lobe, wl));
        }
        // the spires, from the floor out of the water, one on the island
        let floor = cy - 19.0;
        for k in 0..9 {
            let (a, d) = (
                self.dice.unit() * TAU,
                r * self.dice.range((0.1, 0.75)).sqrt() * 0.85,
            );
            let (bx, bz) = (x + d * a.cos(), z + d * a.sin());
            if (bx - island.x).hypot(bz - island.z) < island.r + 2.0 {
                continue;
            }
            let high = if k % 3 == 0 {
                self.dice.range((26.0, 34.0))
            } else {
                self.dice.range((10.0, 22.0))
            };
            let lean = (
                self.dice.signed() * 0.15 * high,
                self.dice.signed() * 0.15 * high,
            );
            self.cones.push(Cone {
                base: [bx, floor - 2.0, bz],
                tip: [bx + lean.0, floor + high, bz + lean.1],
                r: self.dice.range((1.8, 3.4)),
                material: Material::CrystalTeal,
            });
        }
        self.cones.push(Cone {
            base: [island.x, island.top - 2.0, island.z],
            tip: [island.x + 1.0, island.top + 9.0, island.z - 1.0],
            r: 2.2,
            material: Material::CrystalAmber,
        });
        // the stalactites, from the dome's ceiling over the lake
        for _ in 0..12 {
            let (a, d) = (
                self.dice.unit() * TAU,
                r * self.dice.range((0.05, 0.6)).sqrt() * 0.8,
            );
            let (bx, bz) = (x + d * a.cos(), z + d * a.sin());
            let ceiling = cy + CATHEDRAL_UP * (1.0 - (d / (r * 0.86)).powi(2)).max(0.0).sqrt();
            let long = self.dice.range((4.0, 11.0)).min(ceiling - wl as f32 - 4.0);
            if long < 3.0 {
                continue;
            }
            self.cones.push(Cone {
                base: [bx, ceiling + 2.0, bz],
                tip: [bx, ceiling - long, bz],
                r: self.dice.range((1.4, 2.4)),
                material: Material::Gloomrock,
            });
        }
        Station {
            c: [x, cy, z],
            r,
            port: wl as f32 - CATHEDRAL_PORT,
            wl,
            reach: CATHEDRAL_PORT,
            blobs,
        }
    }

    /// The last bell at `c`, its beach rising out of its water toward `toward`.
    fn last_bell(&mut self, c: [f32; 3], toward: (f32, f32)) -> Station {
        let wl = c[1] as i32 + 2;
        let r = LAST_R;
        let beach = Raise {
            x: c[0] + toward.0 * 0.78 * r,
            z: c[2] + toward.1 * 0.78 * r,
            r: 0.6 * r,
            flat: 0.55,
            top: wl as f32 + 1.0,
        };
        let mut main = self.blob(c, r, (11.0, 7.0), 5.0, 0.1);
        main.raise = Some(beach);
        let main = self.bell_blob(main, wl);
        Station {
            c,
            r,
            port: c[1] - 2.0,
            wl,
            reach: STATION_REACH,
            blobs: vec![main],
        }
    }
}

/// The distance from `p` to the segment from `a` to `b`, in 3D.
fn dist_to_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let uu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).max(1e-6);
    let t = ((w[0] * u[0] + w[1] * u[1] + w[2] * u[2]) / uu).clamp(0.0, 1.0);
    let d = [w[0] - t * u[0], w[1] - t * u[1], w[2] - t * u[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Draws the plan from the shape planned so far (`Shape::planned`).
pub(crate) fn plan(shape: &Shape) -> DrownedPlan {
    let site = shape.site;
    let (wx, wz) = window_centre(&site);
    let (dx, dz) = hall_door(&site);
    let window = (wx as f32, wz as f32);
    let door = (dx as f32, dz as f32);
    let (sx, sz) = (site.x as f32, site.z as f32);
    // away from the hall: from la Fenêtre toward the centre column
    let away = (sz - window.1).atan2(sx - window.0);
    let mut p = Planner {
        shape,
        dice: Dice { site, n: 0 },
        prims: Vec::new(),
        cones: Vec::new(),
        bells: Vec::new(),
        stations: Vec::new(),
        dead_ends: Vec::new(),
        window,
    };
    // the last bell, beyond the centre column from the door
    let (ax, az) = (away.cos(), away.sin());
    let last_c = [
        door.0 + ax * LAST_FROM_DOOR,
        LAST_Y,
        door.1 + az * LAST_FROM_DOOR,
    ];
    let radius = p.dice.range(CATHEDRAL_R);
    let ((kx, kz), eyes) = p.cathedral_and_eyes(away, (last_c[0], last_c[2]), radius);
    let cathedral = p.cathedral(kx, kz, radius);
    let last = p.last_bell(last_c, (-ax, -az));
    // each eye's station and route to the cathedral
    let mut stations = vec![cathedral.clone(), last.clone()];
    for eye in &eyes {
        let station = p.eye_station(eye, (kx, kz));
        let chain = p.route(&station, &cathedral);
        stations.extend(chain[..chain.len() - 1].iter().cloned());
    }
    let chain = p.route(&cathedral, &last);
    stations.extend(chain[1..chain.len() - 1].iter().cloned());
    p.stations = stations.clone();
    // the dry passage, from the last bell's beach to the door
    let start = [last_c[0] - ax * 0.7 * LAST_R, last_c[2] - az * 0.7 * LAST_R];
    let flat_end = (
        start[0] - ax * (0.3 * LAST_R + 6.0),
        start[1] - az * (0.3 * LAST_R + 6.0),
    );
    let bend = p.dice.signed() * 7.0;
    let mid = (
        (flat_end.0 + door.0) / 2.0 - az * bend,
        (flat_end.1 + door.1) / 2.0 + ax * bend,
    );
    let mut points = Vec::new();
    let mut s = 0.0;
    let mut prev: Option<(f32, f32)> = None;
    // the last of it straight in along the door's line, as the hall's corridor goes on
    let line_in = (door.0 + ax * DOOR_RUN, door.1 + az * DOOR_RUN);
    for q in [(start[0], start[1]), flat_end, mid, line_in, door] {
        if let Some(prev) = prev {
            s += (q.0 - prev.0).hypot(q.1 - prev.1);
        }
        points.push((q.0, q.1, s));
        prev = Some(q);
    }
    let s0 = points[1].2;
    let path = Path {
        points: points.clone(),
        start: last.wl,
        s0,
        half: 1.7,
        keep_from: window,
        keep_out: (HALL_RADIUS + 1) as f32,
    };
    debug_assert!(path.floor(s) == SLAB_TOP, "the passage reaches la Dalle");
    p.push(Form::Path(path), i32::MIN, Zone::Way);
    // the dead ends, off some of the stations between, clear of all that
    let between: Vec<Station> = stations[2..].to_vec();
    for s in &between {
        if s.blobs.len() > 2 || p.dice.unit() < 0.45 {
            continue;
        }
        let (dx, dz) = (kx - s.c[0], kz - s.c[2]);
        let long = dx.hypot(dz).max(1.0);
        p.dead_end(s, (dx / long, dz / long));
    }
    // the tunnels' beads keep under the water line of every bell they come near, and those near
    // a bell's air are amber
    let bells = p.bells.clone();
    let airs: Vec<(Blob, i32)> = p
        .prims
        .iter()
        .filter_map(|prim| match &prim.form {
            Form::Blob(b) if prim.wl != i32::MAX && b.c[1] + b.up > prim.wl as f32 + 1.0 => {
                Some((b.clone(), prim.wl))
            }
            _ => None,
        })
        .collect();
    for prim in &mut p.prims {
        let (c, r) = match &mut prim.form {
            Form::Bead { c, r } => (c, *r),
            Form::Blob(b) => {
                if prim.wl != i32::MAX {
                    prim.amber = prim.wl;
                }
                let _ = b;
                continue;
            }
            Form::Path(_) => {
                prim.amber = last.wl;
                continue;
            }
        };
        // under the water line over a bell's air (its outline toward the bead) and a skin
        // round it, free to climb (2 a block) farther out, so that a tunnel between two bells at
        // different heights still rises into the higher one
        for (b, wl) in &airs {
            let (dx, dz) = (c[0] - b.c[0], c[2] - b.c[2]);
            let d = dx.hypot(dz);
            let angle = dz.atan2(dx) + b.turn;
            let out = [-0.25, 0.0, 0.25]
                .map(|da| super::wobble(&b.wobble, angle + da))
                .into_iter()
                .fold(f32::MIN, f32::max);
            let edge = b.r * (1.0 + out) + r + 2.0;
            let limit = *wl as f32 - 1.0 - r + (d - edge).max(0.0) * 2.0;
            c[1] = c[1].min(limit);
        }
        for bell in &bells {
            let d = (c[0] - bell.x).hypot(c[2] - bell.z);
            if d < bell.r + AMBER_REACH as f32 && c[1] >= (bell.wl - AMBER_REACH - 2) as f32 {
                prim.amber = prim.amber.max(bell.wl);
            }
        }
    }
    // the box of the carved rows, les Yeux' excepted, and of every skin
    let mut layout = DrownedLayout {
        eyes: eyes.iter().map(|e| (e.x, e.z, e.r)).collect(),
        bells: p.bells.clone(),
        cathedral: (cathedral.c, radius),
        last_bell: (last.c, LAST_R),
        dead_ends: p.dead_ends.clone(),
        passage: points.iter().map(|q| (q.0, q.1)).collect(),
        rows: (i32::MAX, i32::MIN),
        min: (i32::MAX, i32::MAX),
        max: (i32::MIN, i32::MIN),
    };
    for prim in &p.prims {
        layout.min = (layout.min.0.min(prim.min.0), layout.min.1.min(prim.min.1));
        layout.max = (layout.max.0.max(prim.max.0), layout.max.1.max(prim.max.1));
        let rows = match &prim.form {
            Form::Blob(b) if prim.zone != Zone::Eye => (
                (b.c[1] - b.down).max(b.floor - 3.0).ceil() as i32,
                (b.c[1] + b.up).min(b.cap).floor() as i32,
            ),
            Form::Bead { c, r } => ((c[1] - r).ceil() as i32, (c[1] + r).floor() as i32),
            _ => continue,
        };
        layout.rows = (layout.rows.0.min(rows.0), layout.rows.1.max(rows.1));
    }
    let _ = NEAR;
    let mut plan = DrownedPlan {
        eyes,
        prims: p.prims,
        cones: p.cones,
        layout,
        ..DrownedPlan::default()
    };
    plan.index(&site);
    plan
}
