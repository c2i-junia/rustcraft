//! What an electrical device is doing, or why it does not run (`docs/rfcs/electricity.md`,
//! "Statuses"): a device that does not run always says why, on the multimeter.

use serde::{Deserialize, Serialize};

/// What an electrical device is doing, or why it does not run.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerStatus {
    Working,
    /// Nothing to do: nothing to smelt, nobody to power.
    Idle,
    /// It gets less than it asks for, and works that much slower.
    Starved,
    StoppedBySignal,
    NoFuel,
    NoSky,
    Night,
    NoWind,
    /// A rotor's room is taken.
    Blocked,
    NoWater,
    /// A full battery, or a drill whose containers are full.
    Full,
    /// A drill that reached a liquid.
    Flooded,
    /// A drill that reached a block it cannot break.
    Unbreakable,
    /// A drill that reached a block that holds something.
    HitContainer,
    /// A drill that reached a mod's blast shield.
    Shielded,
    /// A drill at the bottom of the world.
    ReachedBottom,
    Charging,
    Discharging,
    /// An open breaker.
    Open,
    /// A device that touches no other electrical block.
    NotConnected,
    /// A device of a network over `MAX_NET_NODES`, in which nothing flows.
    NetworkTooBig,
}

impl PowerStatus {
    /// The key of its name in the lang files: `power.status.<snake_case>`.
    pub fn lang_key(self) -> &'static str {
        match self {
            Self::Working => "power.status.working",
            Self::Idle => "power.status.idle",
            Self::Starved => "power.status.starved",
            Self::StoppedBySignal => "power.status.stopped_by_signal",
            Self::NoFuel => "power.status.no_fuel",
            Self::NoSky => "power.status.no_sky",
            Self::Night => "power.status.night",
            Self::NoWind => "power.status.no_wind",
            Self::Blocked => "power.status.blocked",
            Self::NoWater => "power.status.no_water",
            Self::Full => "power.status.full",
            Self::Flooded => "power.status.flooded",
            Self::Unbreakable => "power.status.unbreakable",
            Self::HitContainer => "power.status.hit_container",
            Self::Shielded => "power.status.shielded",
            Self::ReachedBottom => "power.status.reached_bottom",
            Self::Charging => "power.status.charging",
            Self::Discharging => "power.status.discharging",
            Self::Open => "power.status.open",
            Self::NotConnected => "power.status.not_connected",
            Self::NetworkTooBig => "power.status.network_too_big",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_has_a_key_of_its_own_named_after_it() {
        let all = [
            PowerStatus::Working,
            PowerStatus::Idle,
            PowerStatus::Starved,
            PowerStatus::StoppedBySignal,
            PowerStatus::NoFuel,
            PowerStatus::NoSky,
            PowerStatus::Night,
            PowerStatus::NoWind,
            PowerStatus::Blocked,
            PowerStatus::NoWater,
            PowerStatus::Full,
            PowerStatus::Flooded,
            PowerStatus::Unbreakable,
            PowerStatus::HitContainer,
            PowerStatus::Shielded,
            PowerStatus::ReachedBottom,
            PowerStatus::Charging,
            PowerStatus::Discharging,
            PowerStatus::Open,
            PowerStatus::NotConnected,
            PowerStatus::NetworkTooBig,
        ];
        let mut keys = std::collections::HashSet::new();
        for status in all {
            let key = status.lang_key();
            // the variant's name in snake case
            let snake: String = format!("{status:?}")
                .chars()
                .enumerate()
                .flat_map(|(i, c)| {
                    let lower = c.to_ascii_lowercase();
                    if c.is_ascii_uppercase() && i > 0 {
                        vec!['_', lower]
                    } else {
                        vec![lower]
                    }
                })
                .collect();
            assert_eq!(key, format!("power.status.{snake}"));
            assert!(keys.insert(key), "{status:?}");
        }
    }
}
