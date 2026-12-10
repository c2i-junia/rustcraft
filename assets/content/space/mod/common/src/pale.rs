//! La Pâle: a rounded cube of half size `HALF` hanging at `CENTRE_Y`, `DISTANCE` blocks from the
//! origin's column in a direction drawn from the seed. The pack declares it as a body (its field,
//! its six-way gravity), and lays its cells here: the very cells of the engine's `Body` (the
//! superellipsoid `x⁴ + y⁴ + z⁴ < h⁴` of the offsets from its centre cell, computed in the same
//! `f32` operations), a skin of regolith a few blocks deep over anorthosite with veins of
//! meteoric iron, and craters on every face.
//!
//! A crater is cut along the normal of its face, on the flatter part of the face only (its rim
//! ends within `FACE_LIMIT` of the half size from the face's middle), so that it never crosses an
//! edge: its ground is a height over the face's own surface, a parabolic bowl rising to a raised
//! rim at its radius and falling back to the surface at `RIM_REACH` radii. The younger (smaller)
//! cut the older. The deeper ones hold ice on their floors and some a lit gravity crystal in
//! their wall.

use crate::hash::{hash, splitmix64, unit};
use crate::{Box3, Material, Way};

/// The Pâle's half size, in blocks; the share of the world's gravity it pulls with; the height
/// of its centre; how far its centre lies from the origin's column; how far its field reaches
/// for its half size (the engine's `REACH_SCALE`).
pub const HALF: f32 = 192.0;
pub const STRENGTH: f32 = 0.4;
pub const CENTRE_Y: i32 = 4200;
pub const DISTANCE: i32 = 800;
pub const REACH_SCALE: f32 = 1.6;

/// The craters of each face, and their radii, the smallest more often.
const CRATERS_PER_FACE: usize = 14;
const SMALLEST_CRATER: f32 = 6.0;
const LARGEST_CRATER: f32 = 40.0;
/// How far from the middle of its face a crater's rim reaches at most, as a share of the half
/// size: the face is still a face there, the dominant axis of its cells its normal.
const FACE_LIMIT: f32 = 0.74;
/// Where a crater's rim falls back to the surface, in radii.
const RIM_REACH: f32 = 1.5;
/// A crater's depth and the height of its rim, as shares of its radius, plus a block.
const DEPTH_SHARE: f32 = 0.3;
const RIM_SHARE: f32 = 0.11;
/// The highest rim, over the surface: the box of the Pâle reaches that far over its faces.
pub const RIM_ABOVE: i32 = 6;
/// A crater at least this deep holds ice on its floor, within this share of its radius.
const ICY_DEPTH: f32 = 7.0;
const ICY_FLOOR: f32 = 0.45;
/// How deep the ice goes.
const ICE_DEPTH: f32 = 2.0;
/// A crater of at least this radius may hold gravity crystals in its wall: this chance in a
/// hundred, one or two.
const CRYSTAL_RADIUS: f32 = 12.0;
const CRYSTAL_CHANCE: u64 = 45;
/// The skin of regolith, in blocks: this, and up to two more in patches of `SKIN_PATCH` blocks.
const SKIN: f32 = 3.0;
const SKIN_PATCH: i32 = 5;
/// Deeper than this under the surface no crater reaches: the core, all anorthosite and ore.
const CORE: f32 = 24.0;
/// The veins of meteoric iron in the anorthosite.
const VEINS: u64 = 600;

const SALT_PLACE: u64 = 0x5041_4C45;
const SALT_CRATER: u64 = 1;
const SALT_CRYSTAL: u64 = 2;
const SALT_VEIN: u64 = 3;
const SALT_SKIN: u64 = 4;

/// The fourth power of `v`, as the engine's `bodies::fourth`.
fn fourth(v: f32) -> f32 {
    let square = v * v;
    square * square
}

/// `x⁴ + y⁴ + z⁴`, as the engine's `bodies::norm4`.
fn norm4(v: [f32; 3]) -> f32 {
    fourth(v[0]) + fourth(v[1]) + fourth(v[2])
}

/// The axis of the largest offset, y first, then x, then z among those as large: the face a cell
/// belongs to, as the engine's islets find it.
fn dominant(off: [i32; 3]) -> usize {
    let along = off.map(i32::abs);
    if along[1] >= along[0] && along[1] >= along[2] {
        1
    } else if along[0] >= along[2] {
        0
    } else {
        2
    }
}

/// The two axes across `axis`.
fn across(axis: usize) -> (usize, usize) {
    ((axis + 1) % 3, (axis + 2) % 3)
}

/// A crater: the face it is on (its axis and side), its middle on the face, its radius, the
/// depth of its bowl and the height of its rim, and the box of offsets it may change.
#[derive(Debug, Clone)]
struct Crater {
    axis: usize,
    sign: i32,
    u: f32,
    v: f32,
    radius: f32,
    depth: f32,
    rim: f32,
    icy: bool,
    low: [i32; 3],
    high: [i32; 3],
}

impl Crater {
    /// The height of its ground over the face's surface at `(u, v)` and how far that is from its
    /// middle, in radii; none past its rim.
    fn profile(&self, u: f32, v: f32) -> Option<(f32, f32)> {
        let (du, dv) = (u - self.u, v - self.v);
        let outer = RIM_REACH * self.radius;
        let rho2 = du * du + dv * dv;
        if rho2 >= outer * outer {
            return None;
        }
        let t = rho2.sqrt() / self.radius;
        let height = if t < 1.0 {
            -self.depth + (self.depth + self.rim) * t * t
        } else {
            let f = (RIM_REACH - t) / (RIM_REACH - 1.0);
            self.rim * f * f
        };
        Some((height, t))
    }
}

/// A vein of meteoric iron: a ball of cells, its radius squared.
#[derive(Debug, Clone, Copy)]
struct Vein {
    centre: [i32; 3],
    radius2: i32,
}

/// What a solid cell of the Pâle lies under: how deep it is under the ground, and whether it is
/// under the icy floor of a crater.
struct Ground {
    depth: f32,
    icy: bool,
}

/// The Pâle of a world.
#[derive(Debug, Clone)]
pub struct Pale {
    /// Its centre cell.
    pub centre: [i32; 3],
    pub half: f32,
    key: u64,
    craters: Vec<Crater>,
    veins: Vec<Vein>,
    /// The lit gravity crystals, by their offset from the centre, each with its way.
    crystals: Vec<([i32; 3], Way)>,
}

/// The height of the surface of a face over its middle, at `(u, v)` across it: none past its
/// edge.
fn surface(half: f32, u: f32, v: f32) -> Option<f32> {
    let left = fourth(half) - fourth(u) - fourth(v);
    (left > 0.0).then(|| left.sqrt().sqrt())
}

/// Whether the boxes `a` and `b` meet.
fn meet(a: Box3, b: Box3) -> bool {
    (0..3).all(|i| a.0[i] <= b.1[i] && b.0[i] <= a.1[i])
}

impl Pale {
    /// The Pâle of the world of `seed`.
    pub fn new(seed: u64) -> Self {
        let key = splitmix64(seed ^ SALT_PLACE);
        // a point of the circle of `DISTANCE` around the origin's column, in integers
        let dx = (key % (2 * DISTANCE as u64 + 1)) as i32 - DISTANCE;
        let left = DISTANCE * DISTANCE - dx * dx;
        let mut dz = (left as f64).sqrt() as i32;
        while dz * dz > left {
            dz -= 1;
        }
        while (dz + 1) * (dz + 1) <= left {
            dz += 1;
        }
        if (key >> 32) & 1 == 1 {
            dz = -dz;
        }
        let mut pale = Self {
            centre: [dx, CENTRE_Y, dz],
            half: HALF,
            key,
            craters: Vec::new(),
            veins: Vec::new(),
            crystals: Vec::new(),
        };
        pale.craters = pale.plan_craters();
        pale.veins = pale.plan_veins();
        pale.crystals = pale.plan_crystals();
        pale
    }

    /// How far its field reaches, in its norm.
    pub fn reach(&self) -> f32 {
        REACH_SCALE * self.half
    }

    /// Whether its body holds the cell at `off` from its centre: the engine's
    /// `Body::holds_cell`, in the same operations.
    pub fn holds_cell(&self, off: [i32; 3]) -> bool {
        norm4(off.map(|c| c as f32)) < fourth(self.half)
    }

    /// How far `off` lies from its centre, in its norm.
    pub fn norm(&self, off: [f32; 3]) -> f32 {
        norm4(off).sqrt().sqrt()
    }

    /// The box of cells it may fill, its crater rims included, in world cells.
    pub fn cell_box(&self) -> Box3 {
        let reach = self.half.ceil() as i32 + RIM_ABOVE + 1;
        (
            self.centre.map(|c| c - reach),
            self.centre.map(|c| c + reach),
        )
    }

    /// Whether the cell at `off` from its centre lies in the box of a crater: where its cells
    /// may differ from its body's.
    pub fn in_crater(&self, off: [i32; 3]) -> bool {
        self.craters
            .iter()
            .any(|c| meet((c.low, c.high), (off, off)))
    }

    /// The lit gravity crystals, by their offset from the centre, each with its way.
    pub fn crystals(&self) -> impl Iterator<Item = ([i32; 3], Way)> + '_ {
        self.crystals.iter().copied()
    }

    /// A few dozen craters, `CRATERS_PER_FACE` on each face, the larger first on each, so that
    /// the smaller, younger, cut them.
    fn plan_craters(&self) -> Vec<Crater> {
        let mut all = Vec::new();
        for face in 0..6 {
            let (axis, sign) = (face / 2, if face % 2 == 0 { 1 } else { -1 });
            let mut craters: Vec<Crater> = Vec::new();
            for index in 0..CRATERS_PER_FACE as i32 {
                for attempt in 0..8 {
                    let h = |k: i32| {
                        unit(hash(
                            self.key,
                            SALT_CRATER,
                            [face as i32, index, attempt * 4 + k],
                        ))
                    };
                    let t = h(0);
                    let radius = SMALLEST_CRATER + (LARGEST_CRATER - SMALLEST_CRATER) * t * t * t;
                    let limit = FACE_LIMIT * self.half - RIM_REACH * radius;
                    let u = (h(1) * 2.0 - 1.0) * limit;
                    let v = (h(2) * 2.0 - 1.0) * limit;
                    // overlaps, but no crater nearly on another's middle
                    let crowded = craters.iter().any(|c| {
                        let (du, dv) = (c.u - u, c.v - v);
                        (du * du + dv * dv).sqrt() < 0.6 * (c.radius + radius)
                    });
                    if crowded {
                        continue;
                    }
                    craters.push(self.crater(axis, sign, u, v, radius));
                    break;
                }
            }
            craters.sort_by(|a, b| b.radius.total_cmp(&a.radius));
            all.extend(craters);
        }
        all
    }

    /// The crater of radius `radius` at `(u, v)` on the face of `axis` toward `sign`.
    fn crater(&self, axis: usize, sign: i32, u: f32, v: f32, radius: f32) -> Crater {
        let depth = DEPTH_SHARE * radius + 1.0;
        let rim = RIM_SHARE * radius + 1.0;
        let outer = RIM_REACH * radius;
        // the surface is lowest at the corner of its square farthest from the face's middle
        let far = |c: f32| c.abs() + outer + 1.0;
        let lowest = surface(self.half, far(u), far(v)).unwrap_or(0.0);
        let (a, b) = across(axis);
        let mut low = [0; 3];
        let mut high = [0; 3];
        let (near, top) = (
            (lowest - depth - 2.0).floor() as i32,
            (self.half + rim + 1.0).ceil() as i32,
        );
        if sign > 0 {
            (low[axis], high[axis]) = (near, top);
        } else {
            (low[axis], high[axis]) = (-top, -near);
        }
        (low[a], high[a]) = (
            (u - outer - 1.0).floor() as i32,
            (u + outer + 1.0).ceil() as i32,
        );
        (low[b], high[b]) = (
            (v - outer - 1.0).floor() as i32,
            (v + outer + 1.0).ceil() as i32,
        );
        Crater {
            axis,
            sign,
            u,
            v,
            radius,
            depth,
            rim,
            icy: depth >= ICY_DEPTH,
            low,
            high,
        }
    }

    /// Veins of meteoric iron deep in the anorthosite.
    fn plan_veins(&self) -> Vec<Vein> {
        let span = self.half as i32 - 12;
        (0..VEINS)
            .filter_map(|index| {
                let h = |k: i32| hash(self.key, SALT_VEIN, [index as i32, k, 0]);
                let draw = |k: i32| (h(k) % (2 * span as u64 + 1)) as i32 - span;
                let centre = [draw(0), draw(1), draw(2)];
                let deep = self.norm(centre.map(|c| c as f32)) < self.half - SKIN - 6.0;
                deep.then(|| Vein {
                    centre,
                    radius2: 2 + (h(3) % 5) as i32,
                })
            })
            .collect()
    }

    /// The lit gravity crystals of the walls of the larger craters: each in the air over the
    /// bowl's slope, most of the way out to the rim, facing the wall beside it, or the ground
    /// under it where it has no wall beside it.
    fn plan_crystals(&self) -> Vec<([i32; 3], Way)> {
        const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
        const DIRECTIONS: [(f32, f32); 8] = [
            (1.0, 0.0),
            (D, D),
            (0.0, 1.0),
            (-D, D),
            (-1.0, 0.0),
            (-D, -D),
            (0.0, -1.0),
            (D, -D),
        ];
        let all: Vec<&Crater> = self.craters.iter().collect();
        let mut crystals = Vec::new();
        for (index, crater) in self.craters.iter().enumerate() {
            let h = |k: i32| hash(self.key, SALT_CRYSTAL, [index as i32, k, 0]);
            if crater.radius < CRYSTAL_RADIUS || h(0) % 100 >= CRYSTAL_CHANCE {
                continue;
            }
            let (a, b) = across(crater.axis);
            for k in 0..1 + (h(1) % 2) as i32 {
                let (du, dv) = DIRECTIONS[(h(2 + k) % 8) as usize];
                let (u, v) = (
                    (crater.u + du * 0.8 * crater.radius).round() as i32,
                    (crater.v + dv * 0.8 * crater.radius).round() as i32,
                );
                let cell = |w: i32| {
                    let mut off = [0; 3];
                    off[crater.axis] = crater.sign * w;
                    off[a] = u;
                    off[b] = v;
                    off
                };
                let top = (self.half + crater.rim + 2.0) as i32;
                let Some(w) = (0..top)
                    .rev()
                    .find(|&w| self.ground(cell(w), &all).is_some())
                else {
                    continue;
                };
                let at = cell(w + 1);
                if self.ground(at, &all).is_some() {
                    continue;
                }
                // the wall is outward, away from the crater's middle, along the larger step
                let mut wall = at;
                if du.abs() >= dv.abs() {
                    wall[a] += du.signum() as i32;
                } else {
                    wall[b] += dv.signum() as i32;
                }
                let way = if self.ground(wall, &all).is_some() {
                    if du.abs() >= dv.abs() {
                        Way::along(a, du.signum() as i32)
                    } else {
                        Way::along(b, dv.signum() as i32)
                    }
                } else {
                    Way::along(crater.axis, -crater.sign)
                };
                crystals.push((at, way));
            }
        }
        crystals
    }

    /// The ground at the cell `off` from its centre, if it is solid, with `craters` those that
    /// may change it.
    fn ground(&self, off: [i32; 3], craters: &[&Crater]) -> Option<Ground> {
        let f = off.map(|c| c as f32);
        let held = self.holds_cell(off);
        let axis = dominant(off);
        let sign = off[axis].signum();
        let (a, b) = across(axis);
        let (u, v, w) = (f[a], f[b], f[axis].abs());
        let s = surface(self.half, u, v)?;
        let mut ground = 0.0;
        let mut icy = false;
        let mut touched = false;
        for crater in craters {
            if crater.axis != axis || crater.sign != sign {
                continue;
            }
            if let Some((height, t)) = crater.profile(u, v) {
                touched = true;
                if t < 1.0 {
                    ground = height;
                    icy = crater.icy && t < ICY_FLOOR;
                } else if height > ground {
                    ground = height;
                    icy = false;
                }
            }
        }
        let solid = if !touched {
            held
        } else if ground < 0.0 {
            held && w - s < ground
        } else {
            held || w - s < ground
        };
        if !solid {
            return None;
        }
        // how deep under the ground: along its face's normal to the cratered ground, along the
        // other axes to the body's surface (near an edge, the next face is nearer)
        let mut depth = s + ground - w;
        for other in [a, b] {
            let (c, d) = across(other);
            if let Some(side) = surface(self.half, f[c], f[d]) {
                depth = depth.min(side - f[other].abs());
            }
        }
        Some(Ground { depth, icy })
    }

    /// What the cell at `off` from its centre is made of, if anything, with `craters`, `veins`
    /// and `crystals` those that may change it.
    fn material(
        &self,
        off: [i32; 3],
        craters: &[&Crater],
        veins: &[Vein],
        crystals: &[([i32; 3], Way)],
    ) -> Option<Material> {
        if let Some(&(_, way)) = crystals.iter().find(|(at, _)| *at == off) {
            return Some(Material::Crystal(way));
        }
        let core = fourth(self.half - CORE);
        let ground = if norm4(off.map(|c| c as f32)) < core {
            Ground {
                depth: CORE,
                icy: false,
            }
        } else {
            self.ground(off, craters)?
        };
        if ground.icy && ground.depth < ICE_DEPTH {
            return Some(Material::Ice);
        }
        let patch = off.map(|c| c.div_euclid(SKIN_PATCH));
        let skin = SKIN + (hash(self.key, SALT_SKIN, patch) % 3) as f32;
        if ground.depth < skin {
            return Some(Material::Regolith);
        }
        let ore = veins.iter().any(|vein| {
            let d = [0, 1, 2].map(|i| off[i] - vein.centre[i]);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= vein.radius2
        });
        Some(if ore {
            Material::MeteoricIron
        } else {
            Material::Anorthosite
        })
    }

    /// What the cell `cell` of the world is made of, if anything: one cell, for the tests and
    /// the planning.
    pub fn material_at(&self, cell: [i32; 3]) -> Option<Material> {
        let off = [0, 1, 2].map(|i| cell[i] - self.centre[i]);
        let craters: Vec<&Crater> = self.craters.iter().collect();
        self.material(off, &craters, &self.veins, &self.crystals)
    }

    /// Calls `put` with each cell of the chunk whose lowest cell is `low` that it fills, and
    /// returns whether it filled any.
    pub fn fill_chunk(&self, low: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        let chunk = (low, low.map(|c| c + 15));
        if !meet(chunk, self.cell_box()) {
            return false;
        }
        let first = [0, 1, 2].map(|i| low[i] - self.centre[i]);
        let last = first.map(|c| c + 15);
        let offsets = (first, last);
        let craters: Vec<&Crater> = self
            .craters
            .iter()
            .filter(|c| meet((c.low, c.high), offsets))
            .collect();
        let veins: Vec<Vein> = self
            .veins
            .iter()
            .filter(|vein| {
                let r = (vein.radius2 as f32).sqrt().ceil() as i32;
                meet(
                    (vein.centre.map(|c| c - r), vein.centre.map(|c| c + r)),
                    offsets,
                )
            })
            .copied()
            .collect();
        let crystals: Vec<([i32; 3], Way)> = self
            .crystals
            .iter()
            .filter(|(at, _)| meet((*at, *at), offsets))
            .copied()
            .collect();
        let mut any = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let off = [
                        first[0] + x as i32,
                        first[1] + y as i32,
                        first[2] + z as i32,
                    ];
                    if let Some(material) = self.material(off, &craters, &veins, &crystals) {
                        put(crate::cell_index(x, y, z), material);
                        any = true;
                    }
                }
            }
        }
        any
    }
}
