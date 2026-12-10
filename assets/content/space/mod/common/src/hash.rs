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

/// A value noise in `-1..1` over the cells, its lattice `spacing` blocks apart, smooth between.
pub fn noise(key: u64, salt: u64, at: [i32; 3], spacing: i32) -> f32 {
    let lattice = at.map(|c| c.div_euclid(spacing));
    let frac = at.map(|c| {
        let t = c.rem_euclid(spacing) as f32 / spacing as f32;
        t * t * (3.0 - 2.0 * t)
    });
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
