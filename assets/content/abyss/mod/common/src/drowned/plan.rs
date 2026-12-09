//! The caves' plan: les Yeux and their shafts and chambers, the naves joining the chambers in a
//! tree and in loops, the stations (chambers, most with a bell) strung on routes down to the cathedral
//! and on to the last bell, the tunnels between them, the dead ends, the cathedral's spires and
//! stalactites, and the dry passage to the hall's door.

use std::f32::consts::{PI, TAU};

use super::{
    Bell, Blob, Cone, DrownedLayout, DrownedPlan, Eye, Form, Path, Prim, Raise, Zone, AMBER_REACH,
    NEAR, RIM, SHELL, TOP, WOBBLE,
};
use crate::lagoon::TALUS_Y;
use crate::needles::NeedlePlan;
use crate::site::draw;
use crate::{
    hall_door, wall_radius, window_centre, Material, Shape, Site, FLOOR_Y, HALL_RADIUS, SLAB_TOP,
    WATER_TOP,
};

/// The most a blob's outline wobbles out of its radius, in shares of it.
pub(crate) const WOBBLE_MOST: f32 = 0.2;
/// The most swimming a leg between two bells is planned for, told from the plan (`leg`): under
/// the 40 the tests hold the way to, and the 45 the air lasts (15 s at 3 blocks/s).
const MAX_LEG: f32 = 24.0;
/// The least gap between two stations of a route, and their radius at most.
const STATION_GAP: f32 = 12.0;
const STATION_R: (f32, f32) = (8.0, 18.0);
/// A bell station's height over its centre (drawn), under it, and its floor under it; its
/// tunnels leave `PORT` under its centre, and its water line is `LINE` over it.
const STATION_UP: (f32, f32) = (13.0, 17.0);
const STATION_DOWN: f32 = 11.0;
const STATION_FLOOR: f32 = 8.0;
const PORT: f32 = 5.0;
const LINE: i32 = 2;
/// What a bell station adds to a leg's swim: the dive from its water line to its tunnels.
const STATION_REACH: f32 = (PORT as i32 + LINE) as f32;
/// How many times a station steps 3 blocks away from a blob it meets before it shares its water
/// line.
const STEPS_AWAY: usize = 6;
/// What a sump coming into the air of a station adds to how much a route's leg is too long.
const SUMP_INTO: f32 = 1000.0;
/// A station whose water line is more than `DIVE_UNDER` under that of a bell it meets goes down
/// under it, `DIVE` deeper at a time, `DIVES` times at most, before it shares that line.
const DIVE_UNDER: i32 = 12;
const DIVE: f32 = 6.0;
const DIVES: usize = 3;
/// How many times a station narrows (by a fifth) to keep clear of the bells it meets.
const SHRINKS: usize = 4;
/// How many ways out of its station a dead end tries.
const DEAD_END_TRIES: usize = 6;
/// How many times a route is drawn at most while a leg of it is longer than `MAX_LEG` and
/// `LEG_SLACK` (a station left out or pushed aside).
const ROUTE_TRIES: usize = 10;
/// How far a route's middle bows aside, try by try (round the eyes' chambers, ...).
const ROUTE_BOWS: [f32; ROUTE_TRIES] =
    [0.0, 20.0, -20.0, 40.0, -40.0, 60.0, -60.0, 30.0, -30.0, 0.0];
const LEG_SLACK: f32 = 6.0;
/// How much longer than the straight line a tunnel's swim is planned for (its winding).
const WINDING: f32 = 1.2;
/// The tunnels' radius at least and at most, and the step between their beads in shares of
/// their radius.
const TUNNEL: (f32, f32) = (5.5, 7.5);
const BEAD_STEP: f32 = 0.35;
/// How steeply a tunnel climbs out from under a bell's water line, blocks a block.
const CLIMB: f32 = 4.0;
/// A pocket of air over a tunnel every `POCKET_STEP` along it at most: its radius, its height over
/// and under its centre.
const POCKET_STEP: f32 = 16.0;
const POCKET: (f32, (f32, f32)) = (5.0, (4.0, 4.0));
/// How far from la Fenêtre's centre the caves' low parts keep, but the passage (`HALL_RADIUS` +
/// 1): the hall's dome, its skin and a margin.
const HALL_CLEAR: f32 = HALL_RADIUS as f32 + 8.0;
/// The lowest a tunnel's cells come over the hall: over its dome (40 high), its skin and a margin.
const HALL_OVER: i32 = SLAB_TOP + 60;
/// Les Yeux, one in each of the Lagoon's bodies of water of `BODY_LEAST` columns at least, and
/// one more for each `BODY_MORE` of a bigger one, `SAME_BODY_APART` apart: their hole's radius,
/// at least and at most, its rim within the body's water by `IN_WATER`, and how far apart their
/// rims keep.
const BODY_LEAST: usize = 20;
const BODY_MORE: usize = 9000;
const SAME_BODY_APART: f32 = 70.0;
const EYE_RADIUS: (f32, f32) = (2.0, 14.0);
const IN_WATER: f32 = 0.5;
const EYES_APART: f32 = 3.0;
/// How far in from the wall's radius les Yeux keep.
const FROM_WALL: f32 = 3.0;
/// How many rays round a needle its outline is looked at along.
const NEEDLE_ROUND: usize = 48;
/// The eye's chamber: its centre's height, its height over and under it, its radius at least and
/// at most (the eye's own and `EYE_CHAMBER_MORE`, within them). Its water line, the caves' upper
/// one, is 14 under the caves' top: room for the naves' air, and a dive down the shaft short
/// enough to reach air.
const EYE_CHAMBER_Y: f32 = -291.0;
const EYE_CHAMBER_UP: f32 = 14.0;
const EYE_CHAMBER_DOWN: f32 = 12.0;
const EYE_CHAMBER_R: (f32, f32) = (24.0, 32.0);
const EYE_CHAMBER_MORE: f32 = 14.0;
/// The galleries between the eyes' chambers, half drowned at their water line, where a nave
/// cannot go through: their radius at least and at most, and how far their air keeps from a
/// shaft's water (else they dip under it).
const GALLERY: (f32, f32) = (5.5, 7.5);
const GALLERY_CLEAR: f32 = 3.0;
/// How many times a gallery's bead sinks under the lines it meets, at most.
const GALLERY_SINKS: usize = 3;
/// How far a gallery or a nave swerves aside round the shafts, tries in shares of its length (to
/// 90).
const GALLERY_SWERVES: [f32; 7] = [0.0, 0.15, -0.15, 0.3, -0.3, 0.45, -0.45];
/// The naves between the eyes' chambers: strings of wide blobs, each a bell at the chambers'
/// water line (an all-water hall up to it where its air would come near a shaft's water). A
/// blob's radius, its air over the line and its water under it, at least and at most; the step
/// between two in shares of the radius; how far a nave bows aside, in shares of its length (to
/// 100); a bay to one side of a blob, one in so many, and its radius in shares of the blob's.
const NAVE_R: (f32, f32) = (13.0, 20.0);
const NAVE_AIR: (f32, f32) = (9.0, 17.0);
const NAVE_DEEP: (f32, f32) = (14.0, 24.0);
const NAVE_STEP: f32 = 0.8;
const NAVE_BOW: f32 = 0.2;
const BAY: f32 = 0.4;
const BAY_R: (f32, f32) = (0.55, 0.8);
/// How many times a nave's blob narrows (by a fifth) to keep clear of what it meets.
const NAVE_SHRINKS: usize = 3;
/// How far from the centre column a nave's skin keeps (the region's reach is 340, along x and
/// z).
const NAVE_WITHIN: f32 = 300.0;
/// Two eyes' chambers this near that the tree does not join are joined by a nave too, among the
/// `LOOP_NEAREST` nearest of each: the caves are a web, not a tree.
const LOOP_REACH: f32 = 140.0;
/// How far a nave's blob keeps from a tunnel's bead (drawn before the naves), along x and z,
/// where their rows meet: the tunnel is never pulled down under the nave's air.
const NAVE_TUNNEL_CLEAR: f32 = 6.0;
const LOOP_NEAREST: usize = 2;
/// A nave's pillars: one in a blob of `PILLAR_FROM` radius at least, one in so many; their
/// radius; and its stalactites over its air, at most so many.
const PILLAR_FROM: f32 = 15.0;
const PILLAR: f32 = 0.45;
const PILLAR_R: (f32, f32) = (2.4, 3.6);
const NAVE_STALACTITES: usize = 3;
/// A nave's blob is at most so many times its radius high over its centre and deep under it:
/// its skin, drawn round the blob grown by its thickness, would be thinner on a blob much
/// taller than wide.
const NAVE_TALL: f32 = 0.9;
/// How far under the eye chamber's water line its tunnels leave.
const EYE_PORT: i32 = 7;
/// A shaft's radius at its foot at most: a dome keeps clear of its water by 2, so that the air is
/// within reach of the dive down it.
const SHAFT_FOOT: f32 = 6.0;
/// The share of a shaft's rows that go straight down from its hole.
const STRAIGHT: f32 = 0.35;
/// How near the chamber of the eye it joins an eye opens into it, along x and z.
const SHARE: f32 = 32.0;
/// An eye opening into another's chamber farther than its shaft leans under an eye of its own
/// has a lobe of that chamber under it, of this radius, its shaft leaning no more.
const LOBE_R: f32 = 14.0;
const LOBE_LEAN: f32 = 6.0;
/// How many domes of air an eye's chamber has at most.
const DOMES: usize = 6;
/// How far from the cathedral an eye joining it is at least, along x and z.
const DESCENT: f32 = 170.0;
/// The cosine of the least angle at the cathedral between the eye joining it and the last bell.
const DESCENT_FROM_LAST: f32 = 0.35;
/// The cathedral: its centre's height, its radius at least, its height over and under its
/// centre, its water line over its centre, and its tunnels' height under the line.
const CATHEDRAL_Y: f32 = -334.0;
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

/// An eye's chamber, drawn before it is made: its centre, radius and water line, and which way
/// it lies from the eye.
#[derive(Clone, Copy, Debug)]
struct EyeChamber {
    c: [f32; 3],
    r: f32,
    wl: i32,
    toward: (f32, f32),
}

/// The plan being drawn.
struct Planner<'a> {
    shape: &'a Shape,
    dice: Dice,
    prims: Vec<Prim>,
    cones: Vec<Cone>,
    /// The naves' pillars and stalactites, kept at the end where no tunnel goes by them.
    nave_cones: Vec<Cone>,
    bells: Vec<Bell>,
    stations: Vec<Station>,
    dead_ends: Vec<([f32; 3], f32)>,
    /// Where the way's tunnels may take a pocket of air (`pockets`): a bead's centre and radius.
    pockets: Vec<([f32; 3], f32)>,
    /// The beads of the galleries (`gallery`), as blobs: their air is the bells' to keep under.
    galleries: Vec<(Blob, i32)>,
    /// The forms of the galleries, their beads under the line among them.
    gallery_prims: std::ops::Range<usize>,
    window: (f32, f32),
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// The swim of a leg from the air of `a` to that of `b`, told from the plan.
fn leg(a: &Station, b: &Station) -> f32 {
    let gap = (flat(a.c, b.c) - a.r - b.r).max(0.0);
    // (the tunnel runs at the lower port, from a sump under the higher station)
    WINDING * gap + (b.port - a.port).abs() + a.reach + b.reach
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
            guide: None,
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
        self.prims[..among]
            .iter()
            .enumerate()
            .find_map(|(i, p)| match &p.form {
                // (an eye's chamber, all water up to its flat ceiling, takes a bell at that line)
                Form::Blob(o) if p.wl == i32::MAX && p.zone == Zone::Way && o.cap < TOP as f32 => {
                    let line = o.cap as i32;
                    let widest =
                        |b: &Blob| b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
                    let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                    let rows =
                        o.c[1] - o.down - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < o.cap;
                    (line != wl && apart < 0.0 && rows).then_some((line, o.c))
                }
                Form::Blob(o) if p.wl != wl => {
                    let widest =
                        |b: &Blob| b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
                    let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                    let rows = o.c[1] - o.down - 2.0 < b.c[1] + b.up
                        && b.c[1] - b.down - 2.0 < o.c[1] + o.up;
                    (apart < 0.0 && rows).then_some((p.wl, o.c))
                }
                // (a gallery's bead, half air or under the line)
                Form::Bead { c, r }
                    if p.wl != wl && (p.wl != i32::MAX || self.gallery_prims.contains(&i)) =>
                {
                    let widest = b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
                    let apart = flat(*c, b.c) - r - widest - 2.0;
                    let rows = c[1] - r - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < c[1] + r;
                    (apart < 0.0 && rows).then_some((p.wl, *c))
                }
                _ => None,
            })
    }

    /// Whether `(x, z)` at `margin` keeps clear of the hall.
    fn clear_of_hall(&self, x: f32, z: f32, margin: f32) -> bool {
        (x - self.window.0).hypot(z - self.window.1) >= HALL_CLEAR + margin
    }

    /// Les Yeux: in each of the Lagoon's bodies of water big enough (`bodies`), one where it is
    /// deepest in it, and in the biggest more, apart; each as wide as the water round it allows,
    /// clear of the needles and the islands, the rivers' curtains, the basins, the aerial roots,
    /// the wall and each other.
    fn eyes(&mut self) -> Vec<Eye> {
        let shape = self.shape;
        let site = self.site();
        let mut eyes: Vec<Eye> = Vec::new();
        for body in super::bodies::bodies(shape) {
            if body.cells < BODY_LEAST {
                break;
            }
            let wanted = 1 + body.cells / BODY_MORE;
            let mut own: Vec<(f32, f32)> = Vec::new();
            for &(x, z, far) in &body.inner {
                if own.len() == wanted {
                    break;
                }
                let (x, z) = (x as f32 + 0.5, z as f32 + 0.5);
                if own
                    .iter()
                    .any(|o| (x - o.0).hypot(z - o.1) < SAME_BODY_APART)
                {
                    continue;
                }
                // its rim under the body's water
                let r = ((far - RIM - IN_WATER) / (1.0 + WOBBLE_MOST * 0.8))
                    .clamp(EYE_RADIUS.0, EYE_RADIUS.1);
                let wobble = self.dice.wobble(WOBBLE_MOST * 0.8);
                let eye = Eye { x, z, r, wobble };
                // the hole and its rim keep clear of the rest (the aprons may meet)
                let lip = eye.lip();
                let angle = (z - site.z as f32).atan2(x - site.x as f32);
                let from_centre = (x - site.x as f32).hypot(z - site.z as f32);
                // the needles, and the islands (short ones on the floor)
                let needles = shape
                    .needles
                    .plans
                    .iter()
                    .any(|p| near_needle(shape, p, (x, z), lip + 2.0));
                let curtains = shape.rivers.plans.iter().any(|p| {
                    let (c, a) = (p.river.curtain, p.river.angle);
                    let (cx, cz) = (site.x as f32 + c * a.cos(), site.z as f32 + c * a.sin());
                    (x - cx).hypot(z - cz) < lip + p.half + 4.0
                });
                if from_centre + lip > wall_radius(shape, TALUS_Y, angle) - FROM_WALL
                    || needles
                    || curtains
                    // (a basin may stand over its water: only its rows under the water's top)
                    || crate::basins::near(shape, (x, z), (TOP - 40, WATER_TOP), lip + 1.0)
                    || crate::roots::near_aerial(shape, (x, z), lip + 2.0)
                    || eyes
                        .iter()
                        .any(|e| (x - e.x).hypot(z - e.z) < lip + e.lip() + EYES_APART)
                {
                    continue;
                }
                own.push((x, z));
                eyes.push(eye);
            }
        }
        eyes
    }

    /// The cathedral's centre (under les Yeux' chambers): drawn round the side away from the hall
    /// (all round if not), far enough from the last bell for the route down to it, the route
    /// clear of the hall; of the draws, the nearest to les Yeux all told.
    fn cathedral_centre(
        &mut self,
        away: f32,
        last: (f32, f32),
        radius: f32,
        eyes: &[Eye],
    ) -> (f32, f32) {
        let site = self.site();
        let (sx, sz) = (site.x as f32, site.z as f32);
        let mut best: Option<(f32, (f32, f32))> = None;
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
            // (its route comes into the last bell aside from the dry passage, which leaves it
            // toward the door, against `away`)
            let toward_door = -((x - last.0) * away.cos() + (z - last.1) * away.sin()) / from_last;
            if !(CATHEDRAL_FROM_LAST.0..=CATHEDRAL_FROM_LAST.1).contains(&from_last)
                || toward_door > 0.5
                || !self.clear_of_hall(x, z, radius * 1.3)
                || segment_from(self.window, (x, z), last) < HALL_CLEAR + STATION_R.1 + 6.0
            {
                continue;
            }
            let score: f32 = eyes.iter().map(|e| (x - e.x).hypot(z - e.z)).sum();
            if best.is_none_or(|(b, _)| score < b) {
                best = Some((score, (x, z)));
            }
        }
        best.map_or((sx, sz - 120.0), |b| b.1)
    }

    /// The tree the routes follow: from the cathedral (`0`), each eye (`1 + i`) joined to the
    /// nearest of those joined already, the nearest first (the shortest tree: its routes never
    /// cross); as `(eye, the one it joins)`, in the order joined. An eye joins the cathedral,
    /// under the eyes' chambers, only from `DESCENT` away at least, for the route down to have
    /// room for its bells.
    fn tree(k: (f32, f32), last: (f32, f32), eyes: &[Eye]) -> Vec<(usize, usize)> {
        let at = |n: usize| {
            if n == 0 {
                k
            } else {
                (eyes[n - 1].x, eyes[n - 1].z)
            }
        };
        let to_last = (last.0 - k.0, last.1 - k.1);
        let apart = |n: usize, j: usize| {
            let (a, b) = (at(n), at(j));
            let d = (a.0 - b.0).hypot(a.1 - b.1);
            if j != 0 {
                return d;
            }
            // (when every eye is nearer, the farthest; and one on the last bell's side, whose
            // descent would cross the way on to it, only when none is on the others)
            let mut cost = if d < DESCENT { 3.0 * DESCENT - d } else { d };
            let along = ((a.0 - k.0) * to_last.0 + (a.1 - k.1) * to_last.1)
                / (d * to_last.0.hypot(to_last.1)).max(1e-3);
            if along > DESCENT_FROM_LAST {
                cost += 6.0 * DESCENT;
            }
            cost
        };
        let mut joined = vec![0usize];
        let mut edges = Vec::new();
        let mut left: Vec<usize> = (1..=eyes.len()).collect();
        while !left.is_empty() {
            let (li, to, _) = left
                .iter()
                .enumerate()
                .flat_map(|(li, &n)| joined.iter().map(move |&j| (li, n, j)))
                .map(|(li, n, j)| (li, j, apart(n, j)))
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .expect("an eye left");
            let n = left.swap_remove(li);
            joined.push(n);
            edges.push((n, to));
        }
        edges
    }

    /// The chamber under an eye, drawn toward `toward`, and its shaft (`shaft`).
    fn eye_shaft(&mut self, eye: &Eye, toward: (f32, f32)) -> EyeChamber {
        let (dx, dz) = (toward.0 - eye.x, toward.1 - eye.z);
        let long = dx.hypot(dz).max(1.0);
        let (ux, uz) = (dx / long, dz / long);
        let r = (eye.r + EYE_CHAMBER_MORE).clamp(EYE_CHAMBER_R.0, EYE_CHAMBER_R.1);
        let lean = self.dice.range((2.0, 6.0));
        // (all at one height: two chambers that meet share their water line)
        let cy = EYE_CHAMBER_Y;
        let c = [
            eye.x + ux * (0.55 * r + lean),
            cy,
            eye.z + uz * (0.55 * r + lean),
        ];
        let wl = (cy + EYE_CHAMBER_UP) as i32;
        let chamber = EyeChamber {
            c,
            r,
            wl,
            toward: (ux, uz),
        };
        self.shaft(eye, &chamber);
        chamber
    }

    /// A lobe of the eye's chamber `chamber` under `eye`, all water up to its line as the
    /// chamber is: the chamber the eye's shaft goes down into.
    fn lobe(&mut self, eye: &Eye, chamber: &EyeChamber) -> EyeChamber {
        let (dx, dz) = (chamber.c[0] - eye.x, chamber.c[2] - eye.z);
        let long = dx.hypot(dz).max(1e-3);
        let (ux, uz) = (dx / long, dz / long);
        let out = 0.55 * LOBE_R + 0.5 * LOBE_LEAN;
        let c = [eye.x + ux * out, chamber.c[1], eye.z + uz * out];
        let mut lobe = self.blob(c, LOBE_R, (EYE_CHAMBER_UP, EYE_CHAMBER_DOWN), 10.0, 0.12);
        lobe.cap = chamber.wl as f32;
        self.push(Form::Blob(lobe), i32::MAX, Zone::Way);
        EyeChamber {
            c,
            r: LOBE_R,
            ..*chamber
        }
    }

    /// The shaft under an eye, disc by disc from the Lagoon's floor, leaning and narrowing down
    /// into the ceiling of `chamber` on its side toward the eye.
    fn shaft(&mut self, eye: &Eye, chamber: &EyeChamber) {
        let EyeChamber { c, r, wl, .. } = *chamber;
        let (dx, dz) = (eye.x - c[0], eye.z - c[2]);
        let long = dx.hypot(dz).max(1e-3);
        let (ux, uz) = (-dx / long, -dz / long);
        let near = (0.55 * r).min(long);
        let bottom = (c[0] - ux * near, c[2] - uz * near);
        // (as narrow at its foot as under a small chamber: the air beside it is as near)
        let low = (0.3 * r).min(SHAFT_FOOT);
        let (side_x, side_z) = (-uz, ux);
        let bow = self.dice.signed() * 3.0;
        let twist = self.dice.signed() * 0.05;
        let waist = self.dice.range((0.12, 0.3));
        let phase = self.dice.unit() * TAU;
        let rows = FLOOR_Y - 1 - (wl - 3);
        for k in 0..=rows {
            let y = FLOOR_Y - 1 - k;
            let t = k as f32 / rows as f32;
            // (straight down from the hole a while, then leaning)
            let lean = ((t - STRAIGHT) / (1.0 - STRAIGHT)).clamp(0.0, 1.0);
            let eased = lean * lean * (3.0 - 2.0 * lean);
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
    }

    /// The station under an eye whose shaft is made (`eye_shaft`): a water chamber the shaft
    /// opens into on one side, and on its other side, a dome of air, the bell, where it keeps
    /// clear of every water over its line (another eye's shaft): turned round the chamber, else
    /// none.
    fn eye_station(&mut self, draft: &EyeChamber) -> Station {
        let EyeChamber { c, r, wl, toward } = *draft;
        let mut chamber = self.blob(c, r, (EYE_CHAMBER_UP, EYE_CHAMBER_DOWN), 10.0, 0.12);
        chamber.cap = wl as f32;
        let main = self.push(Form::Blob(chamber), i32::MAX, Zone::Way);
        let mut blobs = vec![main];
        let rb = 0.42 * r;
        let ahead = toward.1.atan2(toward.0);
        // domes round it, as many as keep clear of every water over their line (the shaft) and
        // apart from each other: wherever a route comes in, air is near
        let mut domes: Vec<[f32; 3]> = Vec::new();
        for k in 0..16 {
            if domes.len() == DOMES {
                break;
            }
            let turn = ahead + (k / 2) as f32 * 0.8 * if k % 2 == 0 { 1.0 } else { -1.0 };
            let (ux, uz) = (turn.cos(), turn.sin());
            for (out, size, high) in [(0.5, 1.0, 13.0), (0.65, 0.7, 10.0), (0.3, 0.7, 10.0)] {
                let at = [c[0] + ux * out * r, wl as f32 - 1.0, c[2] + uz * out * r];
                if domes.iter().any(|d| flat(*d, at) < 1.3 * rb) {
                    continue;
                }
                let dome = self.blob(at, rb * size, (high, 6.0), 6.0, 0.06);
                if !self.meets_water_over(&dome, wl) {
                    domes.push(at);
                    blobs.push(self.bell_blob(dome, wl));
                    break;
                }
            }
        }
        Station {
            c,
            r: r * (1.0 + WOBBLE_MOST * 0.6),
            port: (wl - EYE_PORT) as f32,
            wl,
            // (and across the chamber to a dome)
            reach: EYE_PORT as f32 + 0.4 * r,
            blobs,
        }
    }

    /// A dome of air in `chamber` as near the foot of the shaft of `eye` as keeps clear of it
    /// and of the others (`meets_water_over`), within the chamber; else none.
    fn dome_by(&mut self, eye: &Eye, chamber: &EyeChamber) {
        let EyeChamber { c, r, wl, .. } = *chamber;
        let (dx, dz) = (eye.x - c[0], eye.z - c[2]);
        let long = dx.hypot(dz).max(1e-3);
        let foot = (0.55 * r).min(long);
        let (fx, fz) = (c[0] + dx / long * foot, c[2] + dz / long * foot);
        let rb = 0.3 * r;
        for ring in 1..10 {
            let d = ring as f32 * 2.0;
            for k in 0..16 {
                let a = k as f32 / 16.0 * TAU;
                let at = [fx + d * a.cos(), wl as f32 - 1.0, fz + d * a.sin()];
                if flat(at, c) > 0.75 * r {
                    continue;
                }
                let dome = self.blob(at, rb, (6.0, 6.0), 6.0, 0.06);
                if !self.meets_water_over(&dome, wl) {
                    self.bell_blob(dome, wl);
                    return;
                }
            }
        }
    }

    /// Whether the blob `b`, of a bell of water line `wl`, meets (within 2) a form whose water
    /// rises over `wl` or whose air is over another line.
    fn meets_water_over(&self, b: &Blob, wl: i32) -> bool {
        self.prims.iter().any(|p| match &p.form {
            Form::Blob(o) if p.wl != wl => {
                let top = (o.c[1] + o.up).min(o.cap);
                if p.wl == i32::MAX && top <= wl as f32 {
                    return false;
                }
                let widest = |b: &Blob| b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
                let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                let rows = o.c[1] - o.down - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < top;
                apart < 0.0 && rows
            }
            _ => false,
        })
    }

    /// A bell chamber round `(x, port, z)`: a blob with a lobe at times, its upper part air over
    /// its water line.
    fn station(&mut self, x: f32, port: f32, z: f32, r: f32) -> Station {
        let cy = port.round() + PORT;
        let up = self.dice.range(STATION_UP);
        let mut main = self.blob(
            [x, cy, z],
            r,
            (up, STATION_DOWN),
            STATION_FLOOR,
            WOBBLE_MOST,
        );
        // low, it keeps out over the hall's dome
        if main.c[1] - STATION_DOWN - SHELL < HALL_OVER as f32 {
            let (dx, dz) = (main.c[0] - self.window.0, main.c[2] - self.window.1);
            let d = dx.hypot(dz).max(1e-3);
            let least = (HALL_RADIUS + 1) as f32 + r * (1.0 + WOBBLE_MOST) + SHELL;
            if d < least {
                main.c[0] = self.window.0 + dx / d * least;
                main.c[2] = self.window.1 + dz / d * least;
            }
        }
        // one that meets a bell already there (the cathedral's lobes, a neighbour's) steps away
        // from it, or else shares its water line if it then meets no other; else it narrows and
        // tries again; a last one that still meets one is left out (its tunnels go on through)
        let before = self.prims.len();
        let mut wl = cy as i32 + LINE;
        let mut placed = false;
        'place: for _ in 0..SHRINKS {
            for step in 0..=STEPS_AWAY {
                let Some((met, o)) = self.met_blob(&main, before, wl) else {
                    placed = true;
                    break 'place;
                };
                if step == STEPS_AWAY {
                    // the bell meets it at its water line, its port under it as ever (but all
                    // water: no line to share)
                    if met == i32::MAX {
                        break;
                    }
                    // (far under that line, it goes down under the bell rather than up to it: a
                    // route would drop as far again after it)
                    if met > wl + DIVE_UNDER {
                        for k in 1..=DIVES {
                            let mut deeper = main.clone();
                            deeper.c[1] -= DIVE * k as f32;
                            deeper.floor -= DIVE * k as f32;
                            let low = deeper.c[1] - STATION_DOWN - SHELL < HALL_OVER as f32;
                            let widest = deeper.r * (1.0 + WOBBLE_MOST) + SHELL;
                            if low && !self.clear_of_hall(deeper.c[0], deeper.c[2], widest) {
                                break;
                            }
                            let line = deeper.c[1] as i32 + LINE;
                            if self.met_blob(&deeper, before, line).is_none() {
                                (main, wl, placed) = (deeper, line, true);
                                break 'place;
                            }
                        }
                    }
                    let mut shared = main.clone();
                    shared.c[1] = (met - LINE) as f32;
                    shared.floor = shared.c[1] - STATION_FLOOR;
                    if self.met_blob(&shared, before, met).is_none() {
                        (main, wl, placed) = (shared, met, true);
                        break 'place;
                    }
                    break;
                }
                let (dx, dz) = (main.c[0] - o[0], main.c[2] - o[2]);
                let long = dx.hypot(dz).max(1e-3);
                main.c[0] += 3.0 * dx / long;
                main.c[2] += 3.0 * dz / long;
            }
            main.r *= 0.8;
        }
        let r = main.r;
        if !placed {
            return Station {
                c: main.c,
                r,
                port: main.c[1] - PORT,
                wl: i32::MAX,
                reach: STATION_REACH,
                blobs: Vec::new(),
            };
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
            let up = self.dice.range((STATION_UP.0 - 3.0, STATION_UP.1 - 3.0));
            let lobe = self.blob(
                lobe,
                rl,
                (up, STATION_DOWN - 2.0),
                STATION_FLOOR - 1.0,
                WOBBLE_MOST,
            );
            if self.met_blob(&lobe, before, wl).is_none() {
                blobs.push(self.bell_blob(lobe, wl));
            }
        }
        Station {
            c: [x, cy, z],
            r,
            port: cy - PORT,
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
        let mut run = 0.0;
        for i in 0..=samples {
            let t = i as f32 / samples as f32;
            let side = bow * (PI * waves * t).sin();
            let p = [
                a[0] + t * (b[0] - a[0]) + sx * side,
                a[1] + t * (b[1] - a[1]) + rise * (PI * t).sin(),
                a[2] + t * (b[2] - a[2]) + sz * side,
            ];
            if last.is_some_and(|q| {
                (p[0] - q[0]).hypot(p[2] - q[2]).hypot(p[1] - q[1]) < BEAD_STEP * r0
            }) && i != samples
            {
                continue;
            }
            if let Some(q) = last {
                run += (p[0] - q[0]).hypot(p[2] - q[2]).hypot(p[1] - q[1]);
            }
            last = Some(p);
            let r = (r0 + swell * (TAU * 1.3 * t + phase).sin()).max(TUNNEL.0);
            self.push(Form::Bead { c: p, r }, i32::MAX, zone);
            if zone == Zone::Way && run >= POCKET_STEP && (0.15..0.85).contains(&t) {
                self.pockets.push((p, r));
                run = 0.0;
            }
        }
    }

    /// A gallery from the chamber `a` to the chamber `b`, both of water line `wl`: beads along a
    /// line bowing sideways, centred on the line, water under it and air over it, so that the
    /// way between the eyes is all along an air's surface; where its air would come near a
    /// shaft's water, it dips under the line.
    fn gallery(&mut self, a: [f32; 3], b: [f32; 3], wl: i32) {
        let (fx, fz) = (b[0] - a[0], b[2] - a[2]);
        let long = fx.hypot(fz).max(1.0);
        let (sx, sz) = (-fz / long, fx / long);
        let scale = (long / 30.0).min(1.0);
        let bow = self.dice.signed() * 8.0 * scale;
        let waves = if self.dice.unit() < 0.5 { 1.0 } else { 2.0 };
        let r0 = self.dice.range(GALLERY);
        let swell = self.dice.range((0.0, 1.0));
        let phase = self.dice.unit() * TAU;
        // the shafts' discs over the line, near enough
        let (lo_x, hi_x) = (a[0].min(b[0]) - 60.0, a[0].max(b[0]) + 60.0);
        let (lo_z, hi_z) = (a[2].min(b[2]) - 60.0, a[2].max(b[2]) + 60.0);
        let shafts: Vec<([f32; 3], f32)> = self
            .prims
            .iter()
            .filter_map(|p| match &p.form {
                Form::Blob(d)
                    if p.zone == Zone::Eye
                        && d.c[1] > wl as f32
                        && (lo_x..hi_x).contains(&d.c[0])
                        && (lo_z..hi_z).contains(&d.c[2]) =>
                {
                    Some((d.c, d.r * (1.0 + WOBBLE_MOST)))
                }
                _ => None,
            })
            .collect();
        let y = wl as f32;
        let own = self.prims.len();
        // the beads along the line bowed by `bow` (a first wave of it, then `waves`), each with
        // whether its air would come near a shaft's water
        let beads = |bow: f32, swerve: f32| {
            let samples = (long * 4.0).ceil() as usize;
            let mut out: Vec<([f32; 3], f32, bool)> = Vec::new();
            let mut last: Option<[f32; 3]> = None;
            for i in 0..=samples {
                let t = i as f32 / samples as f32;
                let side = bow * (PI * waves * t).sin() + swerve * (PI * t).sin();
                let p = [a[0] + t * fx + sx * side, y, a[2] + t * fz + sz * side];
                let r = (r0 + swell * (TAU * 1.1 * t + phase).sin()).max(GALLERY.0 - 0.5);
                if last.is_some_and(|q| flat(p, q) < BEAD_STEP * r) && i != samples {
                    continue;
                }
                last = Some(p);
                let near = shafts
                    .iter()
                    .any(|(d, dr)| d[1] <= y + r + 3.0 && flat(*d, p) < dr + r + GALLERY_CLEAR);
                out.push((p, r, near));
            }
            out
        };
        // swerving round the shafts it would pass under: the swerve that leaves the fewest of
        // its beads under the line
        let beads = GALLERY_SWERVES
            .iter()
            .map(|&k| beads(bow, k * long.min(90.0)))
            .min_by_key(|beads| beads.iter().filter(|b| b.2).count())
            .expect("a swerve");
        // (the centre of the bead laid just before, and its radius)
        let mut last: Option<([f32; 3], f32)> = None;
        for (p, r, near) in beads {
            // where it would meet another line, all water under that line too (a sump), so many
            // times at most, else none: the nave's blobs laid there and round it make the way
            let mut c = if near { [p[0], y - 1.0 - r, p[2]] } else { p };
            let mut sink = near;
            let mut clear = false;
            for _ in 0..=GALLERY_SINKS {
                let ball = Blob {
                    c,
                    r,
                    wobble: [0.0; WOBBLE],
                    turn: 0.0,
                    up: r,
                    down: r,
                    floor: f32::MIN,
                    bumps: 0.0,
                    raise: None,
                    cap: f32::MAX,
                };
                // (all water, it minds only the air beside it: lines under its top)
                let top = c[1] + r;
                let met = if sink {
                    self.met_line(&ball, own, |line| line != i32::MAX && (line as f32) < top)
                } else {
                    self.met_other_line(&ball, own, wl)
                };
                let Some((line, _)) = met else {
                    clear = true;
                    break;
                };
                // (a tunnel's water reaches up to the line)
                let under = if line == i32::MAX { wl } else { line.min(wl) };
                c[1] = c[1].min(under as f32 - 1.0 - r);
                sink = true;
            }
            if !clear {
                last = None;
                continue;
            }
            // a shaft of beads down to the lower of the two, under the higher one
            if let Some((q, qr)) = last {
                let (high, low) = if q[1] > c[1] { (q, c) } else { (c, q) };
                let step = 0.8 * r.min(qr);
                let mut h = high[1] - step;
                while h > low[1] {
                    let at = [high[0], h, high[2]];
                    self.push(
                        Form::Bead {
                            c: at,
                            r: r.min(qr),
                        },
                        i32::MAX,
                        Zone::Way,
                    );
                    h -= step;
                }
            }
            last = Some((c, r));
            if sink {
                // (all water, its top under the line)
                self.push(Form::Bead { c, r }, i32::MAX, Zone::Way);
            } else {
                self.push(Form::Bead { c: p, r }, wl, Zone::Way);
                let blob = Blob {
                    c: p,
                    r,
                    wobble: [0.0; WOBBLE],
                    turn: 0.0,
                    up: r,
                    down: r,
                    floor: f32::MIN,
                    bumps: 0.0,
                    raise: None,
                    cap: f32::MAX,
                };
                self.galleries.push((blob, wl));
            }
        }
    }

    /// A nave from the chamber `a` to the chamber `b`, both of water line `wl`: wide blobs along
    /// a line bowing sideways, each a bell at that line, with bays to the sides, pillars and
    /// stalactites; swerving round the shafts it would pass under, where its blobs are all
    /// water up to the line. Whether every blob of its way was laid (else a gallery goes along
    /// it too).
    fn nave(&mut self, a: [f32; 3], b: [f32; 3], wl: i32) -> bool {
        let (fx, fz) = (b[0] - a[0], b[2] - a[2]);
        let long = fx.hypot(fz).max(1.0);
        let (sx, sz) = (-fz / long, fx / long);
        let bow = self.dice.signed() * NAVE_BOW * long.min(100.0);
        let waves = if self.dice.unit() < 0.5 { 1.0 } else { 2.0 };
        // the blobs drawn along the line: where, how wide, high and deep, how far aside
        let mut drawn: Vec<(f32, Blob, f32)> = Vec::new();
        let mut t = 0.0f32;
        loop {
            let r = self.dice.range(NAVE_R);
            let up = (self.dice.range(NAVE_AIR) + 1.0).min(NAVE_TALL * r);
            let down = self.dice.range(NAVE_DEEP).min(NAVE_TALL * r);
            let floor = down - self.dice.range((2.0, 5.0));
            let mut blob = self.blob(
                [0.0, wl as f32 - 1.0, 0.0],
                r,
                (up, down),
                floor,
                WOBBLE_MOST,
            );
            blob.bumps = 2.0;
            let aside = self.dice.signed() * 0.2 * r;
            drawn.push((t, blob, aside));
            if t >= 1.0 {
                break;
            }
            t = (t + NAVE_STEP * r / long).min(1.0);
        }
        let placed = |swerve: f32| -> Vec<Blob> {
            drawn
                .iter()
                .map(|(t, blob, aside)| {
                    let side = bow * (PI * waves * t).sin() + swerve * (PI * t).sin() + aside;
                    let mut b = blob.clone();
                    b.c[0] = a[0] + t * fx + sx * side;
                    b.c[2] = a[2] + t * fz + sz * side;
                    b
                })
                .collect()
        };
        // the swerve that leaves out the fewest of its blobs, then leaves the fewest all water
        let blobs = GALLERY_SWERVES
            .iter()
            .map(|&k| placed(k * long.min(90.0)))
            .min_by_key(|blobs| {
                let out = blobs
                    .iter()
                    .filter(|b| self.nave_fit((*b).clone(), wl).is_none())
                    .count();
                let water = blobs
                    .iter()
                    .filter(|b| self.meets_water_over(b, wl))
                    .count();
                (out, water)
            })
            .expect("a swerve");
        let mut whole = true;
        for blob in blobs {
            let c = blob.c;
            let r = blob.r;
            whole &= self.nave_blob(blob, wl);
            // a bay to one side
            if self.dice.unit() < BAY {
                let side = if self.dice.unit() < 0.5 { 1.0 } else { -1.0 };
                let rb = r * self.dice.range(BAY_R);
                let off = 0.8 * r + 0.5 * rb;
                let up = self.dice.range(NAVE_AIR).min(NAVE_TALL * rb);
                let down = (self.dice.range(NAVE_DEEP) * 0.7).min(NAVE_TALL * rb);
                let mut bay = self.blob(
                    [c[0] + sx * side * off, c[1], c[2] + sz * side * off],
                    rb,
                    (up, down),
                    down - 2.0,
                    WOBBLE_MOST,
                );
                bay.bumps = 1.6;
                self.nave_blob(bay, wl);
            }
        }
        whole
    }

    /// Adds a blob of a nave of water line `wl`: a bell where its air keeps clear of every water
    /// over its line, else all water up to the line; narrowed while it meets a form of another
    /// line (the cathedral, a station), a basin or the region's edge, and left out if it still
    /// does. Whether it was laid.
    fn nave_blob(&mut self, blob: Blob, wl: i32) -> bool {
        let Some(mut blob) = self.nave_fit(blob, wl) else {
            return false;
        };
        if self.meets_water_over(&blob, wl) {
            // (all water, its flat ceiling the line: the shaft's water goes on into it)
            blob.cap = wl as f32;
            self.push(Form::Blob(blob), i32::MAX, Zone::Way);
        } else {
            self.nave_cones(&blob, wl);
            self.bell_blob(blob, wl);
        }
        true
    }

    /// The nave's blob `blob` of water line `wl` as narrowed as it must be to keep clear of
    /// every form of another line, the tunnels, the basins and the region's edge; none if it
    /// cannot.
    fn nave_fit(&self, mut blob: Blob, wl: i32) -> Option<Blob> {
        let site = self.site();
        let (cx, cz) = (site.x as f32, site.z as f32);
        for _ in 0..=NAVE_SHRINKS {
            let widest = blob.r * (1.0 + WOBBLE_MOST);
            let out = (blob.c[0] - cx).hypot(blob.c[2] - cz) + widest + SHELL;
            let low = (blob.floor - blob.bumps - SHELL).floor() as i32;
            let clear = out <= NAVE_WITHIN
                && self.met_other_line(&blob, self.prims.len(), wl).is_none()
                && !crate::basins::near(
                    self.shape,
                    (blob.c[0], blob.c[2]),
                    (low, WATER_TOP),
                    widest + SHELL,
                );
            if clear {
                return Some(blob);
            }
            blob.r *= 0.8;
            blob.down *= 0.8;
            blob.floor = blob.c[1] - 0.8 * (blob.c[1] - blob.floor);
        }
        None
    }

    /// `met_blob` among the first `among` forms, but the eyes' shafts (which
    /// `meets_water_over` looks at), and the tunnels' beads within `NAVE_TUNNEL_CLEAR`: the
    /// first of a line that `clash` takes.
    fn met_line(
        &self,
        b: &Blob,
        among: usize,
        clash: impl Fn(i32) -> bool,
    ) -> Option<(i32, [f32; 3])> {
        let widest = |b: &Blob| b.r * (1.0 + b.wobble.iter().copied().fold(0.0, f32::max));
        self.prims[..among].iter().find_map(|p| match &p.form {
            Form::Blob(_) if p.zone == Zone::Eye => None,
            Form::Blob(o) if p.wl == i32::MAX && p.zone == Zone::Way && o.cap < TOP as f32 => {
                // (an all-water hall up to its line takes a bell at that line)
                let line = o.cap as i32;
                let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                let rows = o.c[1] - o.down - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < o.cap;
                (clash(line) && apart < 0.0 && rows).then_some((line, o.c))
            }
            Form::Blob(o) if clash(p.wl) => {
                let apart = flat(o.c, b.c) - widest(o) - widest(b) - 2.0;
                let rows =
                    o.c[1] - o.down - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < o.c[1] + o.up;
                (apart < 0.0 && rows).then_some((p.wl, o.c))
            }
            // (a gallery's bead half air at another line, a tunnel's)
            Form::Bead { c, r } if clash(p.wl) => {
                let clear = if p.wl == i32::MAX {
                    NAVE_TUNNEL_CLEAR
                } else {
                    2.0
                };
                let apart = flat(*c, b.c) - r - widest(b) - clear;
                let rows = c[1] - r - 2.0 < b.c[1] + b.up && b.c[1] - b.down - 2.0 < c[1] + r;
                (apart < 0.0 && rows).then_some((p.wl, *c))
            }
            _ => None,
        })
    }

    /// `met_line` for a form of water line `wl`: any other line.
    fn met_other_line(&self, b: &Blob, among: usize, wl: i32) -> Option<(i32, [f32; 3])> {
        self.met_line(b, among, |line| line != wl)
    }

    /// The pillar (at times) and the stalactites of a nave's bell `blob` of water line `wl`.
    fn nave_cones(&mut self, blob: &Blob, wl: i32) {
        let ceiling = |d: f32| {
            (blob.c[1] + blob.up * (1.0 - (d / (0.8 * blob.r)).powi(2)).max(0.0).sqrt())
                .min(blob.cap)
        };
        if blob.r >= PILLAR_FROM && self.dice.unit() < PILLAR {
            let (a, d) = (self.dice.unit() * TAU, self.dice.range((0.0, 0.2)) * blob.r);
            let (x, z) = (blob.c[0] + d * a.cos(), blob.c[2] + d * a.sin());
            let (floor, top) = (blob.floor - blob.bumps, ceiling(d));
            let r = self.dice.range(PILLAR_R);
            let waist = wl as f32 + self.dice.range((1.0, 3.0));
            // a stalagmite and a stalactite that meet: a column, thinner at its waist
            self.nave_cones.push(Cone {
                base: [x, floor - 3.0, z],
                tip: [x, waist + 4.0, z],
                r,
                material: Material::Gloomrock,
            });
            self.nave_cones.push(Cone {
                base: [x, top + 3.0, z],
                tip: [x, waist - 4.0, z],
                r: r * 0.85,
                material: Material::Gloomrock,
            });
        }
        let count = (self.dice.unit() * (NAVE_STALACTITES + 1) as f32) as usize;
        for _ in 0..count {
            let (a, d) = (
                self.dice.unit() * TAU,
                blob.r * self.dice.range((0.05, 0.36)).sqrt(),
            );
            let (x, z) = (blob.c[0] + d * a.cos(), blob.c[2] + d * a.sin());
            let top = ceiling(d);
            let long = self.dice.range((3.0, 8.0)).min(top - wl as f32 - 4.0);
            if long < 2.0 {
                continue;
            }
            self.nave_cones.push(Cone {
                base: [x, top + 2.0, z],
                tip: [x, top - long, z],
                r: self.dice.range((1.2, 2.0)),
                material: Material::Gloomrock,
            });
        }
    }

    /// The stations of a route drawn on the line of `planned` (its ends included), along
    /// `(ux, uz)`, its middle `bow` to one side, each a little to either side of it.
    fn stations_along(
        &mut self,
        planned: &[Station],
        (ux, uz): (f32, f32),
        bow: f32,
    ) -> Vec<Station> {
        let mut chain = vec![planned[0].clone()];
        let sign = if self.dice.unit() < 0.5 { -1.0 } else { 1.0 };
        let n = planned.len() - 2;
        let end = planned[n + 1].port;
        let mut last = planned[0].port;
        for (i, s) in planned[1..=n].iter().enumerate() {
            let t = (i + 1) as f32 / (n + 1) as f32;
            let side = sign * if i % 2 == 0 { 1.0 } else { -1.0 } * self.dice.range((1.0, 5.0))
                + bow * 4.0 * t * (1.0 - t);
            let r = s.r * self.dice.range((0.85, 1.0));
            // (the height left shared among the stations left: one that rose to share a line
            // leaves the more to the next)
            let port = last + (end - last) / (n - i + 1) as f32;
            let station = self.station(s.c[0] - uz * side, port, s.c[2] + ux * side, r);
            if !station.blobs.is_empty() {
                last = station.port;
            }
            chain.push(station);
        }
        chain.push(planned[n + 1].clone());
        chain
    }

    /// The route from `a` to `b`: as few bell chambers between them as keep every leg within
    /// `MAX_LEG`, bowing to either side, and the tunnels; the stations, `a` and `b` included.
    fn route(&mut self, a: &Station, b: &Station, bow: f32) -> Vec<Station> {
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
                // (going down, slowly at first: it leaves the stations at its start's height
                // before it drops under them)
                let fall = t;
                let port = a.port + (b.port - a.port) * fall;
                let along = a.r + r + (room - 2.0 * r * n as f32) * t + 2.0 * r * (i - 1) as f32;
                stations.push(Station {
                    c: [a.c[0] + ux * along, port + PORT, a.c[2] + uz * along],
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
        // (how much a leg is over `MAX_LEG`, but for what a wide end, the eye's chamber, adds
        // to its reach: as wide wherever it starts from)
        let over = |p: &Station, q: &Station| {
            let wide = |s: &Station| (s.reach - STATION_REACH).max(0.0);
            leg(p, q) - MAX_LEG - wide(p) - wide(q)
        };
        let fewest = (0..16)
            .find(|&n| nominal(n).windows(2).all(|w| over(&w[0], &w[1]) <= 0.0))
            .unwrap_or(16);
        // a station left out or pushed aside (`station`) leaves a leg too long: the route is
        // drawn again, a station more every other time, while one is; else the best drawn
        let (prims, bells) = (self.prims.len(), self.bells.len());
        // (and how far the sump going down in the higher station of a leg comes into the air
        // of the lower one, which the tunnel could not pass: worse than any leg too long)
        let sump_in = |p: &Station, q: &Station| {
            let (high, low) = if p.port >= q.port { (p, q) } else { (q, p) };
            if high.port - low.port < PORT {
                return 0.0;
            }
            let edge = low.r * (1.0 + 0.5 * WOBBLE_MOST) + TUNNEL.0 + 2.0;
            let into = edge + 0.25 * high.r - flat(high.c, low.c);
            if into > 0.0 {
                SUMP_INTO + into
            } else {
                0.0
            }
        };
        let longest = |chain: &[Station]| {
            chain
                .windows(2)
                .map(|w| {
                    if w[1].blobs.is_empty() {
                        f32::MAX
                    } else {
                        over(&w[0], &w[1]).max(sump_in(&w[0], &w[1]))
                    }
                })
                .fold(0.0, f32::max)
        };
        let mut best = (f32::MAX, 0, self.dice.n);
        let mut chain = Vec::new();
        let mut tried = 0;
        for (attempt, aside) in ROUTE_BOWS.iter().enumerate() {
            let n = self.dice.n;
            self.prims.truncate(prims);
            self.bells.truncate(bells);
            chain = self.stations_along(&nominal(fewest + attempt / 3), (ux, uz), bow * aside);
            tried = attempt;
            let l = longest(&chain);
            if l < best.0 {
                best = (l, attempt, n);
            }
            if l <= LEG_SLACK {
                break;
            }
        }
        if best.1 != tried {
            self.prims.truncate(prims);
            self.bells.truncate(bells);
            self.dice.n = best.2;
            chain = self.stations_along(
                &nominal(fewest + best.1 / 3),
                (ux, uz),
                bow * ROUTE_BOWS[best.1],
            );
        }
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
        let first = if self.dice.unit() < 0.5 { 1.0 } else { -1.0 };
        let drawn = self.dice.signed() * 0.5;
        // (to the other side, then turned farther, while it meets a form)
        for k in 0..DEAD_END_TRIES {
            let side = if k % 2 == 0 { first } else { -first };
            let turn = drawn + (k / 2) as f32 * 0.45 * side;
            let (ax, az) = (-along.1 * side, along.0 * side);
            let (ux, uz) = (
                ax * turn.cos() - az * turn.sin(),
                ax * turn.sin() + az * turn.cos(),
            );
            let rg = self.dice.range((8.0, 11.0));
            let long = self.dice.range((8.0, 14.0));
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
                    let below = c[1] - 8.0 - (pc[1] + up);
                    let above = (pc[1] - down) - (c[1] + 8.0);
                    let path = dist_to_segment(pc, wall, c) - pr - TUNNEL.1;
                    (gap > 8.0 || below > 6.0 || above > 6.0)
                        && (path > 6.0 || below > 6.0 || above > 6.0)
                });
            if !clear {
                continue;
            }
            self.tunnel(from, c, Zone::DeadEnd);
            let grotto = self.blob(c, rg, (8.0, 7.0), 5.0, WOBBLE_MOST);
            self.push(Form::Blob(grotto), i32::MAX, Zone::DeadEnd);
            self.dead_ends.push((c, rg));
            return;
        }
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

/// Whether a disc of `margin` round `(x, z)` comes near the needle `p`'s rock at the Lagoon's
/// floor: its outline looked at all round (a pool may lie in a bay of an island).
pub(super) fn near_needle(shape: &Shape, p: &NeedlePlan, (x, z): (f32, f32), margin: f32) -> bool {
    let y = FLOOR_Y + 1;
    let (ax, az) = p.axis(y);
    let d = (x - ax).hypot(z - az);
    if d >= p.most(y) + margin {
        return false;
    }
    if d < p.least(y) + margin {
        return true;
    }
    (0..NEEDLE_ROUND).any(|k| {
        let a = k as f32 / NEEDLE_ROUND as f32 * TAU;
        let (c, s) = (a.cos(), a.sin());
        let at = |r: f32| ((ax + c * r).floor() as i32, (az + s * r).floor() as i32);
        let (cx, cz) = at(p.most(y));
        let (r, _) = crate::needles::radius(shape, p, cx, y, cz, c, s);
        let (px, pz) = (ax + c * r, az + s * r);
        (x - px).hypot(z - pz) < margin
    })
}

/// The distance from `p` to the segment from `a` to `b`, along x and z.
fn segment_from(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    dist_to_segment([p.0, 0.0, p.1], [a.0, 0.0, a.1], [b.0, 0.0, b.1])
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
        nave_cones: Vec::new(),
        bells: Vec::new(),
        stations: Vec::new(),
        dead_ends: Vec::new(),
        pockets: Vec::new(),
        galleries: Vec::new(),
        gallery_prims: 0..0,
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
    let eyes = p.eyes();
    let (kx, kz) = p.cathedral_centre(away, (last_c[0], last_c[2]), radius, &eyes);
    let cathedral = p.cathedral(kx, kz, radius);
    let last = p.last_bell(last_c, (-ax, -az));
    // each eye's station, and the route from it to the one it joins in the tree
    let mut stations = vec![cathedral.clone(), last.clone()];
    // (the eyes' stations first, which the routes' stations keep clear of or share the water
    // line of)
    let tree = Planner::tree((kx, kz), (last_c[0], last_c[2]), &eyes);
    // an eye near the chamber of the one it joins opens into that chamber, a chamber of its own
    // being too near the other's shaft
    let mut drafts: Vec<Option<EyeChamber>> = vec![None; eyes.len() + 1];
    let mut owner: Vec<usize> = (0..=eyes.len()).collect();
    // (the chamber or lobe each eye's shaft goes down into)
    let mut pits: Vec<Option<EyeChamber>> = vec![None; eyes.len() + 1];
    for &(n, to) in &tree {
        let eye = &eyes[n - 1];
        if to != 0 {
            let theirs = drafts[to].expect("drawn before");
            let far = (eye.x - theirs.c[0]).hypot(eye.z - theirs.c[2]);
            if far < SHARE {
                let pit = if far > 0.55 * theirs.r + LOBE_LEAN {
                    p.lobe(eye, &theirs)
                } else {
                    theirs
                };
                p.shaft(eye, &pit);
                drafts[n] = Some(theirs);
                pits[n] = Some(pit);
                owner[n] = owner[to];
                continue;
            }
        }
        let toward = if to == 0 {
            (kx, kz)
        } else {
            (eyes[to - 1].x, eyes[to - 1].z)
        };
        drafts[n] = Some(p.eye_shaft(eye, toward));
        pits[n] = drafts[n];
    }
    let mut joined: Vec<Option<Station>> = vec![None; eyes.len() + 1];
    joined[0] = Some(cathedral.clone());
    for &(n, _) in &tree {
        if owner[n] == n {
            let draft = drafts[n].expect("a shaft");
            joined[n] = Some(p.eye_station(&draft));
        }
    }
    // each eye has a dome near where its shaft comes into its chamber (the chamber's own being
    // round its middle): air soon after the dive down the shaft
    for &(n, _) in &tree {
        let pit = pits[n].expect("a shaft");
        p.dome_by(&eyes[n - 1], &pit);
    }
    // the routes down to the cathedral and on to the last bell, then the naves between the eyes'
    // chambers, at their one water line, which keep clear of them
    for &(n, to) in &tree {
        if owner[n] == n && to == 0 {
            let from = joined[n].clone().expect("a station");
            let chain = p.route(&from, &cathedral, 1.0);
            stations.extend(chain[..chain.len() - 1].iter().cloned());
        }
    }
    let chain = p.route(&cathedral, &last, 0.0);
    stations.extend(chain[1..chain.len() - 1].iter().cloned());
    let first = p.prims.len();
    for &(n, to) in &tree {
        if owner[n] == n && to != 0 {
            let from = joined[n].clone().expect("a station");
            // (each end on the far side of its chamber from its own shaft)
            let end = |k: usize| {
                let (e, d) = (&eyes[k - 1], drafts[k].expect("a shaft"));
                let (dx, dz) = (d.c[0] - e.x, d.c[2] - e.z);
                let long = dx.hypot(dz).max(1e-3);
                [
                    d.c[0] + dx / long * 0.3 * d.r,
                    d.c[1],
                    d.c[2] + dz / long * 0.3 * d.r,
                ]
            };
            if !p.nave(end(n), end(owner[to]), from.wl) {
                p.gallery(end(n), end(owner[to]), from.wl);
            }
            stations.push(from);
        }
    }
    // and the loops: chambers near each other that the tree does not join
    let owners: Vec<usize> = (1..=eyes.len()).filter(|&n| owner[n] == n).collect();
    let mut joined_pairs: Vec<(usize, usize)> = tree
        .iter()
        .filter(|&&(_, to)| to != 0)
        .map(|&(n, to)| (n.min(owner[to]), n.max(owner[to])))
        .collect();
    let centre_of = |n: usize| drafts[n].expect("a shaft").c;
    for &n in &owners {
        let mut near: Vec<(f32, usize)> = owners
            .iter()
            .filter(|&&m| m != n)
            .map(|&m| (flat(centre_of(n), centre_of(m)), m))
            .filter(|&(d, _)| d < LOOP_REACH)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, m) in near.iter().take(LOOP_NEAREST) {
            let pair = (n.min(m), n.max(m));
            if joined_pairs.contains(&pair) {
                continue;
            }
            joined_pairs.push(pair);
            let wl = joined[n].as_ref().expect("a station").wl;
            p.nave(centre_of(n), centre_of(m), wl);
        }
    }
    p.gallery_prims = first..p.prims.len();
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
        if s.blobs.is_empty() || p.dice.unit() < 0.45 {
            continue;
        }
        let (dx, dz) = (kx - s.c[0], kz - s.c[2]);
        let long = dx.hypot(dz).max(1.0);
        p.dead_end(s, (dx / long, dz / long));
    }
    // the pockets of air over the way's tunnels, where they meet no other bell
    let pockets = std::mem::take(&mut p.pockets);
    for (c, r) in pockets {
        let wl = (c[1] + r - 2.0).floor() as i32;
        let mut pocket = p.blob([c[0], c[1] + r - 1.0, c[2]], POCKET.0, POCKET.1, 3.0, 0.15);
        pocket.bumps = 0.6;
        let low = pocket.c[1] - POCKET.1 .1 - SHELL < HALL_OVER as f32;
        if (low && !p.clear_of_hall(c[0], c[2], POCKET.0 + SHELL))
            || pocket.c[1] + POCKET.1 .0 > TOP as f32
            || p.met_blob(&pocket, p.prims.len(), wl).is_some()
        {
            continue;
        }
        p.bell_blob(pocket, wl);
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
        .chain(p.galleries.iter().cloned())
        .collect();
    let galleries = p.gallery_prims.clone();
    for (i, prim) in p.prims.iter_mut().enumerate() {
        let (c, r) = match &mut prim.form {
            // (a gallery's, at its line or under it)
            Form::Bead { .. } if galleries.contains(&i) => {
                prim.amber = prim.wl;
                continue;
            }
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
        // over the hall's dome and its skin, with a margin
        let d = (c[0] - window.0).hypot(c[2] - window.1);
        if d < (HALL_RADIUS + 1) as f32 + r + 1.0 {
            c[1] = c[1].max(HALL_OVER as f32 + r);
        }
        // under the water line over a bell's air (its outline toward the bead) and a skin
        // round it, free to climb (`CLIMB`) farther out, so that a tunnel between two bells at
        // different heights still rises into the higher one
        for (b, wl) in &airs {
            // (one over the bell's air, its rock and a margin, is clear of it)
            let top = (b.c[1] + b.up).min(b.cap);
            if c[1] - r > top + 2.0 {
                continue;
            }
            let (dx, dz) = (c[0] - b.c[0], c[2] - b.c[2]);
            let d = dx.hypot(dz);
            let angle = dz.atan2(dx) + b.turn;
            let out = [-0.25, 0.0, 0.25]
                .map(|da| super::wobble(&b.wobble, angle + da))
                .into_iter()
                .fold(f32::MIN, f32::max);
            let edge = b.r * (1.0 + out) + r + 2.0;
            let limit = *wl as f32 - 1.0 - r + (d - edge).max(0.0) * CLIMB;
            if c[1] > limit {
                // (one a little under the air's roof rises over it rather than dive far under
                // it: its tunnel passes over the bell)
                let rise = top + 2.5 + r - c[1];
                if rise < c[1] - limit && rise <= r {
                    c[1] += rise;
                } else {
                    c[1] = limit;
                }
            }
        }
        for bell in &bells {
            let d = (c[0] - bell.x).hypot(c[2] - bell.z);
            if d < bell.r + AMBER_REACH as f32 && c[1] >= (bell.wl - AMBER_REACH - 2) as f32 {
                prim.amber = prim.amber.max(bell.wl);
            }
        }
    }
    // the naves' cones where no bead (a tunnel's, a gallery's) comes near them
    let beads: Vec<([f32; 3], f32)> = p
        .prims
        .iter()
        .filter_map(|prim| match prim.form {
            Form::Bead { c, r } => Some((c, r)),
            _ => None,
        })
        .collect();
    let nave_cones = std::mem::take(&mut p.nave_cones);
    p.cones.extend(nave_cones.into_iter().filter(|cone| {
        beads
            .iter()
            .all(|&(c, r)| dist_to_segment(c, cone.base, cone.tip) > cone.r + r + 2.0)
    }));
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
    plan.guide(&site);
    plan
}
