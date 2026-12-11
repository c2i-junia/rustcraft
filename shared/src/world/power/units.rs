//! The units players read (D3): power in watts, energy in joules, with an SI prefix, from the
//! engine's integer millijoules (per world tick for a power). The symbols are SI, the same in
//! every language, so they stay here rather than in the lang files.

use super::specs::MJ_PER_TICK_PER_WATT;

/// The SI prefix of a quantity shown to a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prefix {
    None,
    Kilo,
    Mega,
    Giga,
}

impl Prefix {
    /// Its symbol, before the unit's: "k" for kilo.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Kilo => "k",
            Self::Mega => "M",
            Self::Giga => "G",
        }
    }

    /// How many times larger than the unit it is: 1000 to its power.
    pub fn factor(self) -> f64 {
        match self {
            Self::None => 1.0,
            Self::Kilo => 1e3,
            Self::Mega => 1e6,
            Self::Giga => 1e9,
        }
    }
}

/// A power of `mj_per_tick` millijoules per world tick, in watts.
pub fn watts(mj_per_tick: u64) -> f64 {
    mj_per_tick as f64 / MJ_PER_TICK_PER_WATT as f64
}

/// An energy of `mj` millijoules, in joules.
pub fn joules(mj: u64) -> f64 {
    mj as f64 / 1000.0
}

/// `value` as a mantissa and the prefix it is counted in: the largest prefix that keeps the
/// mantissa at 1 or more, so that it is under 1000 but past the largest prefix, and under 1 only
/// without a prefix.
pub fn scaled(value: f64) -> (f64, Prefix) {
    let size = value.abs();
    let prefix = [Prefix::Giga, Prefix::Mega, Prefix::Kilo]
        .into_iter()
        .find(|prefix| size >= prefix.factor())
        .unwrap_or(Prefix::None);
    (value / prefix.factor(), prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng};

    #[test]
    fn scaling_keeps_the_value_and_grows_the_prefix_with_it() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let mut values: Vec<f64> = (0..1000)
            .map(|_| 10f64.powf(rng.gen_range(-3.0..14.0)))
            .collect();
        // the boundaries, and just under them
        for prefix in [Prefix::Kilo, Prefix::Mega, Prefix::Giga] {
            values.push(prefix.factor());
            values.push(prefix.factor() * (1.0 - 1e-9));
        }
        values.push(0.0);
        values.sort_by(f64::total_cmp);
        let mut last = Prefix::None;
        for value in values {
            let (mantissa, prefix) = scaled(value);
            assert!(
                (mantissa * prefix.factor() - value).abs() <= value * 1e-12,
                "{value}: {mantissa} {prefix:?}"
            );
            assert!(prefix >= last, "{value}: {prefix:?} after {last:?}");
            last = prefix;
            if prefix != Prefix::None {
                assert!(mantissa >= 1.0, "{value}: {mantissa}");
            }
            if prefix != Prefix::Giga {
                assert!(mantissa < 1000.0, "{value}: {mantissa}");
            }
            // a negative value takes the prefix of its size
            let (negative, same) = scaled(-value);
            assert_eq!((negative, same), (-mantissa, prefix));
        }
    }

    #[test]
    fn a_watt_and_a_joule_are_read_from_the_engines_millijoules() {
        // a watt for a second, its 20 ticks, is a joule
        let one_watt = MJ_PER_TICK_PER_WATT;
        assert_eq!(watts(one_watt), 1.0);
        assert_eq!(joules(one_watt * crate::TICKS_PER_SECOND), 1.0);
    }
}
