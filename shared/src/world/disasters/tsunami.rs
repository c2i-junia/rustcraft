//! The tsunami: a shallow-water simulation on a heightfield of the real land (the virtual-pipes
//! method: water flows between neighbouring cells through pipes driven by the difference of their
//! surfaces; it conserves water, never goes negative, and wets and dries cells by itself).
//!
//! A square domain of `GRID` × `GRID` cells of `CELL` × `CELL` blocks spans sea and land. Its
//! sea edges facing the coming wave are forced by an N-wave: the sea first draws back (a long
//! trough), then the crest comes, then a tail. The other sea edges let the water out. The land
//! shapes the rest: the wave runs up valleys, hills shadow what is behind them, the water flows
//! back.

use bevy::math::{IVec2, Vec2, Vec3};

use super::{DisasterSpec, Phase};

/// The side of a cell, in blocks.
pub const CELL: i32 = 2;
/// The cells along a side of the domain.
pub const GRID: usize = 192;
/// The side of the domain, in blocks.
pub const DOMAIN_BLOCKS: i32 = CELL * GRID as i32;
/// The gravity of the water, in blocks per second squared: lower than a falling body's, for a
/// wave that comes on slower and grander.
pub const GRAVITY: f32 = 18.0;
/// The sub-steps of one world tick (`super::STEP`).
pub const SUBSTEPS: usize = 2;
/// How much of its flow a pipe keeps from one step to the next.
const PIPE_DAMPING: f32 = 0.999;
/// The friction of the ground on shallow water, per second over the depth in blocks.
const FRICTION: f32 = 0.35;
/// The depth under which a cell is dry, in blocks.
pub const DRY: f32 = 0.05;
/// The depth under which a cell of the sea is laid bare by the drawdown, in blocks, once its
/// surface fell `EXPOSED_DROP` under the calm sea: the server drains its voxel water, and the
/// clients draw the water left and the wave over it from then on.
pub const EXPOSED: f32 = 1.5;
/// How far under the calm sea the surface of a cell must fall for it to be laid bare, in blocks:
/// the shallows at rest are not.
const EXPOSED_DROP: f32 = 1.0;

/// The height of the crest in blocks above the sea.
pub fn amplitude(spec: &DisasterSpec) -> f32 {
    6.0 + 5.0 * f32::from(spec.power)
}

/// The N-wave forced on the sea edges, in blocks above the sea, `seconds` after the start: the
/// sea draws back through the omen, the crest comes at the rise, a tail of smaller waves
/// follows, then the sea is calm again for the end.
pub fn forcing(spec: &DisasterSpec, seconds: f32) -> f32 {
    let height = amplitude(spec);
    let trough = spec.durations()[Phase::Omen as usize];
    let crest = 22.0;
    let tail = 40.0;
    if seconds < 0.0 {
        0.0
    } else if seconds < trough {
        -0.55 * height * (std::f32::consts::PI * seconds / trough).sin()
    } else if seconds < trough + crest {
        let t = (seconds - trough) / crest;
        height * (std::f32::consts::PI * t).sin().powf(0.8)
    } else if seconds < trough + crest + tail {
        let t = (seconds - trough - crest) / tail;
        -0.2 * height * (std::f32::consts::TAU * t * 1.5).sin() * (1.0 - t)
    } else {
        0.0
    }
}

/// Where the domain lies: its corner (x, z in blocks) and the way the wave travels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Domain {
    pub corner: IVec2,
    pub heading: Vec2,
}

impl Domain {
    /// The domain of a tsunami: its origin is the open sea where the wave forms; the domain
    /// reaches a little behind it, the rest toward the land along the heading.
    pub fn of(spec: &DisasterSpec) -> Self {
        let heading = spec.heading.normalize_or(Vec2::X);
        let origin = Vec2::new(spec.origin.x as f32, spec.origin.z as f32);
        let centre = origin + heading * (DOMAIN_BLOCKS as f32 * 0.5 - 56.0);
        let half = DOMAIN_BLOCKS / 2;
        Self {
            corner: IVec2::new(
                centre.x.round() as i32 - half,
                centre.y.round() as i32 - half,
            ),
            heading,
        }
    }

    /// The cell holding the block column (x, z), if inside.
    pub fn cell_of(&self, x: i32, z: i32) -> Option<(usize, usize)> {
        let (i, j) = (
            (x - self.corner.x).div_euclid(CELL),
            (z - self.corner.y).div_euclid(CELL),
        );
        (i >= 0 && j >= 0 && (i as usize) < GRID && (j as usize) < GRID)
            .then_some((i as usize, j as usize))
    }

    /// The block (x, z) of the first column of the cell (i, j).
    pub fn block_of(&self, i: usize, j: usize) -> IVec2 {
        self.corner + IVec2::new(i as i32 * CELL, j as i32 * CELL)
    }

    /// The (x, z) of the centre of the cell (i, j), in blocks.
    pub fn centre_of(&self, i: usize, j: usize) -> Vec2 {
        self.block_of(i, j).as_vec2() + Vec2::splat(CELL as f32 * 0.5)
    }
}

/// The state of the water of a tsunami.
#[derive(Debug, Clone)]
pub struct ShallowWater {
    pub domain: Domain,
    /// The height of the ground of each cell, in blocks: the top of its highest solid block.
    pub bed: Vec<f32>,
    /// The depth of water over it, in blocks.
    pub depth: Vec<f32>,
    /// The flows out of each cell to its four neighbours (-x, +x, -z, +z), in blocks³ per second.
    flux: Vec<[f32; 4]>,
    /// The cells of the edges the wave comes from, and when the wave reaches each (seconds of
    /// delay, along the heading).
    forced: Vec<(usize, f32, f32)>,
    /// The other edge cells, each with the inner neighbour it copies (the water leaves there).
    open: Vec<(usize, usize)>,
    pub sea_level: f32,
    /// The cells of the sea at the start: under the sea level and joined to an edge by others.
    pub sea: Vec<bool>,
}

/// The velocity of the water and the height of its surface in each cell, as last stepped: what
/// pushes players and floating blocks.
#[derive(Debug, Clone)]
pub struct CurrentField {
    pub domain: Domain,
    pub surface: Vec<f32>,
    pub bed: Vec<f32>,
    pub velocity: Vec<Vec2>,
}

/// The index of the cell (i, j) in the vectors of a domain, row by row along x.
pub fn index(i: usize, j: usize) -> usize {
    j * GRID + i
}

/// The cells under `sea_level` that an edge of the domain reaches through others under it: the
/// sea, not a hollow of the land.
fn open_sea(bed: &[f32], sea_level: f32) -> Vec<bool> {
    let mut sea = vec![false; GRID * GRID];
    let mut queue: Vec<(usize, usize)> = (0..GRID)
        .flat_map(|k| [(0, k), (GRID - 1, k), (k, 0), (k, GRID - 1)])
        .filter(|&(i, j)| bed[index(i, j)] < sea_level)
        .collect();
    for &(i, j) in &queue {
        sea[index(i, j)] = true;
    }
    while let Some((i, j)) = queue.pop() {
        let neighbours = [
            (i.wrapping_sub(1), j),
            (i + 1, j),
            (i, j.wrapping_sub(1)),
            (i, j + 1),
        ];
        for (ni, nj) in neighbours {
            if ni >= GRID || nj >= GRID {
                continue;
            }
            let cell = index(ni, nj);
            if !sea[cell] && bed[cell] < sea_level {
                sea[cell] = true;
                queue.push((ni, nj));
            }
        }
    }
    sea
}

impl ShallowWater {
    /// A calm sea over `bed` (one height per cell, row by row along x), filled to `sea_level`
    /// where the bed is below it and open to the sea.
    pub fn new(domain: Domain, bed: Vec<f32>, sea_level: f32) -> Self {
        assert_eq!(bed.len(), GRID * GRID);
        let sea = open_sea(&bed, sea_level);
        let depth = bed
            .iter()
            .zip(&sea)
            .map(|(&ground, &sea)| if sea { sea_level - ground } else { 0.0 })
            .collect();
        let mut forced = Vec::new();
        let mut open = Vec::new();
        let celerity = (GRAVITY * 8.0).sqrt();
        let start = (0..GRID)
            .flat_map(|j| [(0, j), (GRID - 1, j)])
            .chain((0..GRID).flat_map(|i| [(i, 0), (i, GRID - 1)]))
            .map(|(i, j)| domain.centre_of(i, j).dot(domain.heading))
            .fold(f32::INFINITY, f32::min);
        let middle = domain.corner.as_vec2() + Vec2::splat(DOMAIN_BLOCKS as f32 * 0.5);
        let side = domain.heading.perp();
        for j in 0..GRID {
            for i in 0..GRID {
                let edge = i == 0 || j == 0 || i == GRID - 1 || j == GRID - 1;
                if !edge {
                    continue;
                }
                let outward = Vec2::new(
                    if i == 0 {
                        -1.0
                    } else if i == GRID - 1 {
                        1.0
                    } else {
                        0.0
                    },
                    if j == 0 {
                        -1.0
                    } else if j == GRID - 1 {
                        1.0
                    } else {
                        0.0
                    },
                );
                let inner = index(i.clamp(1, GRID - 2), j.clamp(1, GRID - 2));
                if outward.dot(domain.heading) < -0.3 {
                    let centre = domain.centre_of(i, j);
                    let along = centre.dot(domain.heading) - start;
                    // a wave of a width, whole in the middle, nothing at the corners: no wall
                    // of water stands along the sides of the domain
                    let across = (centre - middle).dot(side).abs() / (DOMAIN_BLOCKS as f32 * 0.5);
                    let width = 1.0 - ((across - 0.4) / 0.5).clamp(0.0, 1.0);
                    let width = width * width * (3.0 - 2.0 * width);
                    forced.push((index(i, j), along / celerity, width));
                } else {
                    open.push((index(i, j), inner));
                }
            }
        }
        Self {
            domain,
            bed,
            depth,
            flux: vec![[0.0; 4]; GRID * GRID],
            forced,
            open,
            sea_level,
            sea,
        }
    }

    /// Whether the cell (by `index`) was sea and the drawdown has laid it bare.
    pub fn exposed(&self, cell: usize) -> bool {
        self.sea[cell]
            && self.depth[cell] < EXPOSED
            && self.bed[cell] + self.depth[cell] < self.sea_level - EXPOSED_DROP
    }

    /// All the water in the domain, in blocks³.
    pub fn volume(&self) -> f32 {
        self.depth.iter().sum::<f32>() * (CELL * CELL) as f32
    }

    /// Steps the water by `dt` seconds, with the sea forced to `forcing(delay)` blocks above its
    /// level on the edges the wave comes from (`delay` the seconds each edge cell lags), the
    /// whole of it in their middle, less toward the sides.
    pub fn step(&mut self, dt: f32, forcing: impl Fn(f32) -> f32) {
        let sub = dt / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            self.step_pipes(sub);
            for &(cell, delay, width) in &self.forced {
                let level = self.sea_level + forcing(delay) * width;
                self.depth[cell] = (level - self.bed[cell]).max(0.0);
            }
            for &(cell, inner) in &self.open {
                if self.bed[cell] < self.sea_level {
                    let surface = self.bed[inner] + self.depth[inner];
                    self.depth[cell] = (surface - self.bed[cell]).max(0.0);
                }
            }
        }
    }

    /// One step of the pipes, without the edges, which keeps the water of the domain.
    fn step_pipes(&mut self, dt: f32) {
        let area = (CELL * CELL) as f32;
        let pipe = dt * GRAVITY * CELL as f32;
        let neighbours = |i: usize, j: usize| -> [Option<usize>; 4] {
            [
                (i > 0).then(|| index(i - 1, j)),
                (i + 1 < GRID).then(|| index(i + 1, j)),
                (j > 0).then(|| index(i, j - 1)),
                (j + 1 < GRID).then(|| index(i, j + 1)),
            ]
        };
        for j in 0..GRID {
            for i in 0..GRID {
                let cell = index(i, j);
                let depth = self.depth[cell];
                let surface = self.bed[cell] + depth;
                let friction = 1.0 / (1.0 + dt * FRICTION / depth.max(0.3));
                let mut total = 0.0;
                let mut flows = [0.0; 4];
                for (side, neighbour) in neighbours(i, j).into_iter().enumerate() {
                    let Some(neighbour) = neighbour else { continue };
                    let other = self.bed[neighbour] + self.depth[neighbour];
                    let flow = (self.flux[cell][side] * PIPE_DAMPING * friction
                        + pipe * (surface - other))
                        .max(0.0);
                    flows[side] = flow;
                    total += flow;
                }
                let available = depth * area;
                if total * dt > available && total > 0.0 {
                    let scale = available / (total * dt);
                    for flow in &mut flows {
                        *flow *= scale;
                    }
                }
                self.flux[cell] = flows;
            }
        }
        // the flow into each cell is the flow out of its neighbours toward it
        const OPPOSITE: [usize; 4] = [1, 0, 3, 2];
        for j in 0..GRID {
            for i in 0..GRID {
                let cell = index(i, j);
                let outflow: f32 = self.flux[cell].iter().sum();
                let mut inflow = 0.0;
                for (side, neighbour) in neighbours(i, j).into_iter().enumerate() {
                    if let Some(neighbour) = neighbour {
                        inflow += self.flux[neighbour][OPPOSITE[side]];
                    }
                }
                self.depth[cell] = (self.depth[cell] + dt * (inflow - outflow) / area).max(0.0);
            }
        }
    }

    /// The velocity of the water in the cell (i, j), in blocks per second.
    pub fn velocity(&self, i: usize, j: usize) -> Vec2 {
        let cell = index(i, j);
        let depth = self.depth[cell];
        if depth < DRY {
            return Vec2::ZERO;
        }
        let flux = |i: usize, j: usize, side: usize| self.flux[index(i, j)][side];
        let left_in = if i > 0 { flux(i - 1, j, 1) } else { 0.0 };
        let right_in = if i + 1 < GRID { flux(i + 1, j, 0) } else { 0.0 };
        let back_in = if j > 0 { flux(i, j - 1, 3) } else { 0.0 };
        let front_in = if j + 1 < GRID { flux(i, j + 1, 2) } else { 0.0 };
        let [left_out, right_out, back_out, front_out] = self.flux[cell];
        let width = CELL as f32 * depth.max(0.5);
        Vec2::new(
            (left_in - left_out + right_out - right_in) * 0.5 / width,
            (back_in - back_out + front_out - front_in) * 0.5 / width,
        )
        .clamp_length_max(40.0)
    }

    /// The height of the surface in the cell (i, j), in blocks.
    pub fn surface(&self, i: usize, j: usize) -> f32 {
        let cell = index(i, j);
        self.bed[cell] + self.depth[cell]
    }

    /// The velocity and the surface of every cell, for the pushes.
    pub fn current(&self) -> CurrentField {
        let mut velocity = Vec::with_capacity(GRID * GRID);
        let mut surface = Vec::with_capacity(GRID * GRID);
        for j in 0..GRID {
            for i in 0..GRID {
                velocity.push(self.velocity(i, j));
                surface.push(self.surface(i, j));
            }
        }
        CurrentField {
            domain: self.domain,
            surface,
            bed: self.bed.clone(),
            velocity,
        }
    }

    /// Pulls the depth toward `keyframe` (one depth per cell, from the server) by `weight`
    /// (0 to 1): a client's own run never drifts far from the server's.
    pub fn blend_toward(&mut self, keyframe: &[f32], weight: f32) {
        for (depth, key) in self.depth.iter_mut().zip(keyframe) {
            *depth += (key - *depth) * weight;
        }
    }
}

impl CurrentField {
    /// The current at `pos`: the water's velocity where `pos` is under its surface (and above
    /// the bed), else nothing.
    pub fn current_at(&self, pos: Vec3) -> Vec3 {
        let Some((i, j)) = self
            .domain
            .cell_of(pos.x.floor() as i32, pos.z.floor() as i32)
        else {
            return Vec3::ZERO;
        };
        let cell = index(i, j);
        let surface = self.surface[cell];
        let depth = surface - self.bed[cell];
        if depth < 0.4 || pos.y > surface + 0.5 {
            return Vec3::ZERO;
        }
        let flow = self.velocity[cell];
        Vec3::new(flow.x, 0.0, flow.y)
    }

    /// The surface of the water over `pos` if `pos` is in it: under its surface, above its bed,
    /// where it is deep enough to swim.
    pub fn water_at(&self, pos: Vec3) -> Option<f32> {
        let (i, j) = self
            .domain
            .cell_of(pos.x.floor() as i32, pos.z.floor() as i32)?;
        let cell = index(i, j);
        let surface = self.surface[cell];
        (surface - self.bed[cell] > 0.4 && pos.y < surface && pos.y >= self.bed[cell] - 0.5)
            .then_some(surface)
    }

    /// The surface of the water at the column (x, z), if wet.
    pub fn surface_at(&self, x: f32, z: f32) -> Option<f32> {
        let (i, j) = self.domain.cell_of(x.floor() as i32, z.floor() as i32)?;
        let cell = index(i, j);
        (self.surface[cell] - self.bed[cell] > DRY).then_some(self.surface[cell])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::tests::spec;
    use crate::world::disasters::DisasterKind;

    const SEA: f32 = 62.0;

    /// A coast: deep sea for the first third along x, a beach rising to land after.
    fn coast(wall: bool) -> (Domain, Vec<f32>) {
        let domain = Domain {
            corner: IVec2::ZERO,
            heading: Vec2::X,
        };
        let mut bed = vec![0.0; GRID * GRID];
        for j in 0..GRID {
            for i in 0..GRID {
                let x = i as f32 / GRID as f32;
                let mut ground = if x < 0.35 {
                    SEA - 14.0
                } else {
                    SEA - 14.0 + (x - 0.35) * 80.0
                };
                if wall && i == GRID * 11 / 20 && (GRID / 4..GRID * 3 / 4).contains(&j) {
                    ground = SEA + 60.0;
                }
                bed[index(i, j)] = ground;
            }
        }
        (domain, bed)
    }

    #[test]
    fn the_pipes_keep_the_water_and_never_go_negative() {
        let (domain, bed) = coast(false);
        let mut water = ShallowWater::new(domain, bed, SEA);
        // a hump of water in the middle of the sea
        for j in 80..100 {
            for i in 20..40 {
                water.depth[index(i, j)] += 8.0;
            }
        }
        let before = water.volume();
        for _ in 0..200 {
            water.step_pipes(0.025);
        }
        let after = water.volume();
        assert!(
            (after - before).abs() / before < 1e-3,
            "{before} became {after}"
        );
        assert!(water.depth.iter().all(|&depth| depth >= 0.0));
    }

    #[test]
    fn the_sea_draws_back_then_the_wave_floods_beyond_the_beach() {
        let spec = spec(DisasterKind::Tsunami, 3);
        let (domain, bed) = coast(false);
        let mut water = ShallowWater::new(domain, bed, SEA);
        // the first dry cell along the middle row: the beach
        let row = GRID / 2;
        let beach = (0..GRID)
            .find(|&i| water.depth[index(i, row)] < DRY)
            .unwrap();
        let shore = beach - 3;
        let calm = water.surface(shore, row);
        let mut lowest = calm;
        let mut farthest = beach;
        let mut seconds = 0.0;
        while seconds < 120.0 {
            water.step(super::super::STEP, |delay| forcing(&spec, seconds - delay));
            seconds += super::super::STEP;
            lowest = lowest.min(water.surface(shore, row));
            if let Some(wet) = (beach..GRID)
                .rev()
                .find(|&i| water.depth[index(i, row)] > 0.3)
            {
                farthest = farthest.max(wet);
            }
        }
        assert!(
            lowest < calm - 1.0,
            "the sea never drew back: {lowest} vs {calm}"
        );
        assert!(
            farthest > beach + 10,
            "the wave stayed at the beach ({farthest} vs {beach})"
        );
    }

    #[test]
    fn a_wall_shadows_the_land_behind_it() {
        let spec = spec(DisasterKind::Tsunami, 3);
        let (domain, bed) = coast(true);
        let mut water = ShallowWater::new(domain, bed, SEA);
        let behind = (GRID * 11 / 20 + 3, GRID / 2);
        let open = (GRID * 11 / 20 + 3, GRID * 5 / 24);
        let (mut sheltered, mut exposed) = (0.0f32, 0.0f32);
        let mut seconds = 0.0;
        while seconds < 90.0 {
            water.step(super::super::STEP, |delay| forcing(&spec, seconds - delay));
            seconds += super::super::STEP;
            sheltered = sheltered.max(water.depth[index(behind.0, behind.1)]);
            exposed = exposed.max(water.depth[index(open.0, open.1)]);
        }
        assert!(exposed > 0.5, "the wave never reached the open land");
        assert!(
            sheltered < exposed * 0.5,
            "{sheltered} behind the wall vs {exposed}"
        );
    }

    #[test]
    fn the_wave_is_whole_in_the_middle_and_leaves_the_sides_of_the_domain_calm() {
        let spec = spec(DisasterKind::Tsunami, 3);
        let (domain, bed) = coast(false);
        let mut water = ShallowWater::new(domain, bed, SEA);
        let (middle, side) = ((8, GRID / 2), (8, 2));
        let (mut middle_rise, mut side_rise) = (0.0f32, 0.0f32);
        let mut seconds = 0.0;
        while seconds < 60.0 {
            water.step(super::super::STEP, |delay| forcing(&spec, seconds - delay));
            seconds += super::super::STEP;
            middle_rise = middle_rise.max(water.surface(middle.0, middle.1) - SEA);
            side_rise = side_rise.max(water.surface(side.0, side.1) - SEA);
        }
        assert!(middle_rise > 1.0, "no wave came");
        assert!(
            side_rise < middle_rise * 0.5,
            "{side_rise} on the side vs {middle_rise} in the middle"
        );
    }

    #[test]
    fn the_calm_sea_is_not_laid_bare_and_the_drawdown_bares_its_shallows() {
        let spec = spec(DisasterKind::Tsunami, 3);
        let (domain, bed) = coast(false);
        let mut water = ShallowWater::new(domain, bed, SEA);
        let bare = |water: &ShallowWater| (0..GRID * GRID).any(|cell| water.exposed(cell));
        assert!(!bare(&water), "the calm sea is laid bare");
        let mut seconds = 0.0;
        let mut bared = false;
        while seconds < 40.0 {
            water.step(super::super::STEP, |delay| forcing(&spec, seconds - delay));
            seconds += super::super::STEP;
            bared |= bare(&water);
        }
        assert!(bared, "the drawdown bared nothing");
    }
}
