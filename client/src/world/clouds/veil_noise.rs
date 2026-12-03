//! The noises the sea of clouds of a veil is shaped with (`veil.wgsl`), made once on the CPU,
//! each tiling: a plane of 256 by 256 texels and a cube of 32 by 32 by 32.

use shared::world::splitmix64;

/// The side of the plane of noise, in texels.
pub const PLANE: usize = 256;

/// The side of the cube of noise, in texels.
pub const CUBE: usize = 32;

/// The seed of the noises: fixed, so that every veil of every world has the same clouds.
const SEED: u64 = 0x0E11_5EA0_C10D_2026;

/// A series of numbers in `[0, 1)`.
struct Series(u64);

impl Series {
    fn next(&mut self) -> f32 {
        self.0 = splitmix64(self.0);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Gradient noise over a grid of `period` by `period` cells that wraps around, in `[-0.7, 0.7]`
/// or so.
struct Perlin {
    period: i32,
    gradients: Vec<[f32; 2]>,
}

impl Perlin {
    fn new(period: i32, series: &mut Series) -> Self {
        let gradients = (0..period * period)
            .map(|_| {
                let angle = series.next() * std::f32::consts::TAU;
                [angle.cos(), angle.sin()]
            })
            .collect();
        Self { period, gradients }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let (cx, cy) = (x.floor(), y.floor());
        let (fx, fy) = (x - cx, y - cy);
        let (cx, cy) = (cx as i32, cy as i32);
        let dot = |i: i32, j: i32, dx: f32, dy: f32| {
            let p = self.period;
            let g = self.gradients[((cy + j).rem_euclid(p) * p + (cx + i).rem_euclid(p)) as usize];
            g[0] * dx + g[1] * dy
        };
        let fade = |t: f32| t * t * t * (t * (t * 6. - 15.) + 10.);
        let (u, v) = (fade(fx), fade(fy));
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        lerp(
            lerp(dot(0, 0, fx, fy), dot(1, 0, fx - 1., fy), u),
            lerp(dot(0, 1, fx, fy - 1.), dot(1, 1, fx - 1., fy - 1.), u),
            v,
        )
    }
}

/// Cellular noise over a grid of cells that wraps around, one point per cell: the distance to
/// the nearest point, in cells, in `D` dimensions.
struct Worley<const D: usize> {
    period: i32,
    points: Vec<[f32; D]>,
}

impl<const D: usize> Worley<D> {
    fn new(period: i32, series: &mut Series) -> Self {
        let points = (0..period.pow(D as u32))
            .map(|_| std::array::from_fn(|_| series.next()))
            .collect();
        Self { period, points }
    }

    fn at(&self, at: [f32; D]) -> f32 {
        let cell: [i32; D] = std::array::from_fn(|i| at[i].floor() as i32);
        let mut nearest = f32::MAX;
        for neighbour in 0..3usize.pow(D as u32) {
            let offset: [i32; D] =
                std::array::from_fn(|i| (neighbour / 3usize.pow(i as u32) % 3) as i32 - 1);
            let mut index = 0;
            for i in (0..D).rev() {
                index = index * self.period + (cell[i] + offset[i]).rem_euclid(self.period);
            }
            let point = self.points[index as usize];
            let distance: f32 = (0..D)
                .map(|i| (cell[i] + offset[i]) as f32 + point[i] - at[i])
                .map(|d| d * d)
                .sum();
            nearest = nearest.min(distance);
        }
        nearest.sqrt()
    }
}

fn byte(value: f32) -> u8 {
    (value.clamp(0., 1.) * 255.).round() as u8
}

/// The plane of noise, RGBA by texel, row after row:
///
/// - red, gradient noise of 5 octaves (4 to 64 cells across), around 0.5;
/// - green, inverted cellular noise of 3 octaves (4 to 16 cells), the billows of the heads;
/// - blue, gradient noise of 2 low octaves (2 and 4 cells), around 0.5, the masses;
/// - alpha, white noise with its low frequencies taken out, to scatter the steps of the rays.
pub fn plane() -> Vec<u8> {
    let mut series = Series(SEED);
    let fine: Vec<Perlin> = [4, 8, 16, 32, 64]
        .iter()
        .map(|&p| Perlin::new(p, &mut series))
        .collect();
    let billows: Vec<Worley<2>> = [4, 8, 16]
        .iter()
        .map(|&p| Worley::new(p, &mut series))
        .collect();
    let low: Vec<Perlin> = [2, 4]
        .iter()
        .map(|&p| Perlin::new(p, &mut series))
        .collect();
    let n = PLANE;
    let mut out = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let mut red = 0.;
            let mut amplitude = 0.5;
            for octave in &fine {
                let p = octave.period as f32;
                red += amplitude * octave.at(u * p, v * p);
                amplitude *= 0.5;
            }
            let mut green = 0.;
            for (octave, weight) in billows.iter().zip([0.625, 0.25, 0.125]) {
                let p = octave.period as f32;
                green += weight * (1. - (octave.at([u * p, v * p]) * 1.25).min(1.));
            }
            let blue = 0.65 * low[0].at(u * 2., v * 2.) + 0.35 * low[1].at(u * 4., v * 4.);
            let i = (y * n + x) * 4;
            out[i] = byte(red * 0.9 + 0.5);
            out[i + 1] = byte(green);
            out[i + 2] = byte(blue * 1.1 + 0.5);
        }
    }
    // White noise minus the mean of its 3 by 3 neighbourhood
    let white: Vec<f32> = (0..n * n).map(|_| series.next()).collect();
    for y in 0..n {
        for x in 0..n {
            let mut mean = 0.;
            for j in [n - 1, 0, 1] {
                for i in [n - 1, 0, 1] {
                    mean += white[((y + j) % n) * n + (x + i) % n];
                }
            }
            out[(y * n + x) * 4 + 3] = byte(white[y * n + x] - mean / 9. + 0.5);
        }
    }
    out
}

/// The cube of noise, one byte by texel, x fastest, then y, then z: inverted cellular noise of
/// 3 octaves (4 to 16 cells across), which erodes the clouds near the eye.
pub fn cube() -> Vec<u8> {
    let mut series = Series(SEED ^ 0x3D);
    let octaves: Vec<Worley<3>> = [4, 8, 16]
        .iter()
        .map(|&p| Worley::new(p, &mut series))
        .collect();
    let n = CUBE;
    let mut out = vec![0u8; n * n * n];
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let at = [x, y, z].map(|c| c as f32 / n as f32);
                let mut value = 0.;
                for (octave, weight) in octaves.iter().zip([0.625, 0.25, 0.125]) {
                    let p = octave.period as f32;
                    value += weight * (1. - (octave.at(at.map(|c| c * p)) * 1.2).min(1.));
                }
                out[(z * n + y) * n + x] = byte(value);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The texels of `data` (`channels` bytes each, `channel` read) along the edge `x = 0` and
    /// `x = n - 1` of a plane of side `n`, by rows.
    fn edge_jump(data: &[u8], n: usize, channels: usize, channel: usize) -> f32 {
        let at = |x: usize, y: usize| data[(y * n + x) * channels + channel] as f32;
        // across the seam, as within the plane
        let seam: f32 = (0..n).map(|y| (at(0, y) - at(n - 1, y)).abs()).sum::<f32>() / n as f32;
        let inside: f32 = (0..n)
            .map(|y| (at(n / 2, y) - at(n / 2 - 1, y)).abs())
            .sum::<f32>()
            / n as f32;
        seam / inside.max(1.)
    }

    #[test]
    fn the_plane_wraps_around_without_a_seam_and_spreads_its_values() {
        let plane = plane();
        assert_eq!(plane.len(), PLANE * PLANE * 4);
        // the smooth noises change across the edge no more than within
        for channel in 0..3 {
            let jump = edge_jump(&plane, PLANE, 4, channel);
            assert!(jump < 2., "channel {channel}: {jump}");
        }
        for channel in 0..4 {
            let values: Vec<u8> = plane.iter().skip(channel).step_by(4).copied().collect();
            let (low, high) = (values.iter().min().unwrap(), values.iter().max().unwrap());
            assert!(high - low > 120, "channel {channel}: {low}..{high}");
        }
    }

    #[test]
    fn the_cube_wraps_around_without_a_seam() {
        let cube = cube();
        assert_eq!(cube.len(), CUBE * CUBE * CUBE);
        // a slice at z = 0 wraps around along x
        let slice = &cube[..CUBE * CUBE];
        let jump = edge_jump(slice, CUBE, 1, 0);
        assert!(jump < 2., "{jump}");
    }

    #[test]
    fn the_noises_are_the_same_every_time() {
        assert_eq!(plane(), plane());
        assert_eq!(cube(), cube());
    }
}
