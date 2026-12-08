//! The chance of the habitants: a small deterministic generator (SplitMix64) and the mixing of
//! seeds, the same on every machine and every target. No float function but `+ - * /` touches
//! what is persisted, so the personas come out bit for bit the same everywhere.

/// A deterministic generator of numbers, SplitMix64. Cheap to make: make one per decision from a
/// seed mixed with what the decision is about ([`mix`]).
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// A generator started at `seed`.
    pub fn new(seed: u64) -> Self {
        Rng { state: seed }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        finalize(self.state)
    }

    /// A number in `[0, 1)`, with 24 random bits.
    pub fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A number in `[low, high)`.
    pub fn range_f32(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.f32()
    }

    /// A whole number in `[low, high]` (`low` when `high < low`).
    pub fn range_u32(&mut self, low: u32, high: u32) -> u32 {
        if high <= low {
            return low;
        }
        let span = u64::from(high - low) + 1;
        low + (self.next_u64() % span) as u32
    }

    /// An index below `len` (0 when `len` is 0).
    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() % len as u64) as usize
        }
    }

    /// True with the probability `p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }

    /// One of `items`, `None` when it is empty.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            Some(&items[self.index(items.len())])
        }
    }

    /// One of `items`, each as likely as its weight; `None` when they all weigh nothing.
    pub fn weighted<'a, T>(&mut self, items: &'a [(T, u32)]) -> Option<&'a T> {
        let total: u64 = items.iter().map(|(_, w)| u64::from(*w)).sum();
        if total == 0 {
            return None;
        }
        let mut roll = self.next_u64() % total;
        for (item, weight) in items {
            if roll < u64::from(*weight) {
                return Some(item);
            }
            roll -= u64::from(*weight);
        }
        None
    }
}

/// The finalizer of SplitMix64: 64 bits well spread from any 64 bits.
fn finalize(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A seed made of `seed` and `parts`, different for each of them and in each order:
/// `mix(seed, &[persona, day])` seeds the sessions of a persona on a day.
pub fn mix(seed: u64, parts: &[u64]) -> u64 {
    let mut h = finalize(seed ^ 0x6A09_E667_F3BC_C908);
    for part in parts {
        h = finalize(h ^ finalize(part.wrapping_add(0x9E37_79B9_7F4A_7C15)));
    }
    h
}

/// A seed from a text (FNV-1a), to mix a name or a word into a seed.
pub fn hash_str(text: &str) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in text.bytes() {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0100_0000_01B3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        // SplitMix64's first output for 0, as published.
        assert_eq!(Rng::new(0).next_u64(), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn numbers_stay_in_their_ranges() {
        let mut rng = Rng::new(7);
        for _ in 0..10_000 {
            let f = rng.f32();
            assert!((0.0..1.0).contains(&f));
            let n = rng.range_u32(3, 9);
            assert!((3..=9).contains(&n));
            assert!(rng.index(5) < 5);
        }
    }

    #[test]
    fn mixing_depends_on_every_part_and_its_order() {
        assert_ne!(mix(1, &[2, 3]), mix(1, &[3, 2]));
        assert_ne!(mix(1, &[2]), mix(2, &[2]));
        assert_eq!(mix(5, &[6, 7]), mix(5, &[6, 7]));
    }
}
