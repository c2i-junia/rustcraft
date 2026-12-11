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
    /// A full battery, a drill whose containers are full, or an air regenerator whose room is.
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
    /// A device that needs the world around it (a rotor, water, the strikes, digging, mobs, a
    /// furnace's dialog) on a vehicle's grid, where it does nothing
    /// (`PowerKind::works_aboard`, `docs/rfcs/electricity-aboard.md`).
    NotOnVehicles,
    /// A drill in a world whose rule `drilling` is off.
    ForbiddenByRule,
    /// An air regenerator that breathes into no sealed room.
    NotSealed,
    /// A device of vehicles (a ship plug, an electric motor, an ion thruster) in the world,
    /// where it does nothing (`PowerKind::works_in_world`).
    OnlyOnVehicles,
    /// A ship plug whose front rests against no shore socket, or a socket no plug rests against
    /// (`docs/rfcs/electricity-aboard.md`, A11).
    Unplugged,
}

impl PowerStatus {
    /// Every status, in the order of their declaration.
    pub const ALL: [PowerStatus; 26] = [
        Self::Working,
        Self::Idle,
        Self::Starved,
        Self::StoppedBySignal,
        Self::NoFuel,
        Self::NoSky,
        Self::Night,
        Self::NoWind,
        Self::Blocked,
        Self::NoWater,
        Self::Full,
        Self::Flooded,
        Self::Unbreakable,
        Self::HitContainer,
        Self::Shielded,
        Self::ReachedBottom,
        Self::Charging,
        Self::Discharging,
        Self::Open,
        Self::NotConnected,
        Self::NetworkTooBig,
        Self::NotOnVehicles,
        Self::ForbiddenByRule,
        Self::NotSealed,
        Self::OnlyOnVehicles,
        Self::Unplugged,
    ];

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
            Self::NotOnVehicles => "power.status.not_on_vehicles",
            Self::ForbiddenByRule => "power.status.forbidden_by_rule",
            Self::NotSealed => "power.status.not_sealed",
            Self::OnlyOnVehicles => "power.status.only_on_vehicles",
            Self::Unplugged => "power.status.unplugged",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_has_a_key_of_its_own_named_after_it() {
        let mut keys = std::collections::HashSet::new();
        for status in PowerStatus::ALL {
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
