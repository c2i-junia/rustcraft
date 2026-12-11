//! The randomness of space: hashes of the seed, a salt and integers, and a value noise over the
//! cells. Integer arithmetic, and `f32` sums and products only, so that a cell is the same
//! whichever chunk asks for it first.

/// Sebastiano Vigna's splitmix64, as the engine's.
pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A hash of `key`, `salt` and the integers `at`.
pub fn hash(key: u64, salt: u64, at: [i32; 3]) -> u64 {
    let mut h = splitmix64(key ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    for v in at {
        h = splitmix64(h ^ v as u32 as u64);
    }
    h
}

/// A number in `0..1` from the high bits of `h`.
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// A value noise in `-1..1` over the points, its lattice `spacing` blocks apart, smooth between.
pub fn noise_at(key: u64, salt: u64, at: [f32; 3], spacing: f32) -> f32 {
    let scaled = at.map(|c| c / spacing);
    let lattice = scaled.map(|c| c.floor() as i32);
    let frac = [0, 1, 2].map(|i| scaled[i] - lattice[i] as f32);
    blend(key, salt, lattice, frac)
}

/// A value noise in `-1..1` over the cells, its lattice `spacing` blocks apart, smooth between.
pub fn noise(key: u64, salt: u64, at: [i32; 3], spacing: i32) -> f32 {
    let lattice = at.map(|c| c.div_euclid(spacing));
    let frac = at.map(|c| c.rem_euclid(spacing) as f32 / spacing as f32);
    blend(key, salt, lattice, frac)
}

/// The noise at the point `frac` (each in `0..1`) of the cell `lattice` of its lattice.
fn blend(key: u64, salt: u64, lattice: [i32; 3], frac: [f32; 3]) -> f32 {
    let frac = frac.map(|t| t * t * (3.0 - 2.0 * t));
    let corner = |dx: i32, dy: i32, dz: i32| {
        let h = hash(
            key,
            salt,
            [lattice[0] + dx, lattice[1] + dy, lattice[2] + dz],
        );
        unit(h) * 2.0 - 1.0
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), frac[0]);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), frac[0]);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), frac[0]);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), frac[0]);
    lerp(lerp(x00, x10, frac[1]), lerp(x01, x11, frac[1]), frac[2])
}

/// A direction, a unit, drawn evenly over the ball from `key`, `salt` and `at`.
pub fn way(key: u64, salt: u64, at: [i32; 2]) -> [f32; 3] {
    (0..)
        .find_map(|attempt| {
            let h = hash(key, salt, [at[0], at[1], attempt]);
            let v = [h, splitmix64(h), splitmix64(!h)].map(|h| unit(h) * 2.0 - 1.0);
            let squares = dot(v, v);
            // the corners of the box are drawn again
            (0.01..1.0).contains(&squares).then(|| {
                let length = squares.sqrt();
                v.map(|c| c / length)
            })
        })
        .expect("half of the draws are in the ball")
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far `a` is from `b`.
pub fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [0, 1, 2].map(|i| a[i] - b[i]);
    dot(d, d).sqrt()
}

/// 0 under `low`, 1 over `high`, smooth between.
pub fn smoothstep(low: f32, high: f32, v: f32) -> f32 {
    let t = ((v - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
