//! The numbers of each electrical block: what it makes, draws or stores, in the engine's units
//! (D3), integer millijoules, a rate per world tick (20 a second). The content gives them in W
//! and kJ, in the `power: (watts, capacity, cost)` of a block (`PowerDef`); a block without it
//! takes its kind's (`PowerKind::default_props`).

use serde::{Deserialize, Serialize};

use super::PowerKind;
use crate::content::present;
use crate::world::BlockId;

/// A watt is a joule a second, 50 millijoules a tick of the world's 20.
pub const MJ_PER_TICK_PER_WATT: u64 = 50;
/// A kilojoule.
pub const MJ_PER_KJ: u64 = 1_000_000;
/// What a drill spends on a block beyond `PowerProps::cost`, per point of its hardness.
pub const DRILL_KJ_PER_HARDNESS: f32 = 1.5;
/// The ticks an induction furnace takes to smelt an item at full power.
pub const INDUCTION_COOK_TICKS: u16 = 100;
/// What a fuel gives a combustion generator for each tick it would burn in a furnace
/// (`fuel_ticks`), in joules: a coal 32 kJ, whatever the generator's power, so that a fuel smelts
/// as many items in an induction furnace as in a furnace.
pub const FUEL_JOULES_PER_TICK: u64 = 20;
/// `FUEL_JOULES_PER_TICK` in millijoules.
pub const FUEL_MJ_PER_TICK: u64 = FUEL_JOULES_PER_TICK * 1000;
/// The most a field of `power:` converts to, a terajoule (or 20 TW): far above any machine, and
/// far below what a sum of thousands of them could overflow.
const MAX_MJ: f64 = 1e15;

/// The `power:` of a block in a content file: `(watts: W, capacity: kJ, cost: kJ)`, each
/// optional.
#[derive(Deserialize, Default, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PowerDef {
    /// What a producer makes, a consumer draws, or a battery takes and gives at most; for the
    /// water wheel, per point of water.
    #[serde(default, deserialize_with = "present")]
    pub watts: Option<f32>,
    /// A battery's store, a Tesla coil's or a ship plug's buffer, or a lightning rod's strike.
    #[serde(default, deserialize_with = "present")]
    pub capacity: Option<f32>,
    /// What a smelt or a dug block costs.
    #[serde(default, deserialize_with = "present")]
    pub cost: Option<f32>,
}

/// What an electrical block makes, draws or stores, in the engine's units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerProps {
    /// mJ per tick: `PowerDef::watts`.
    pub rate: u64,
    /// mJ: `PowerDef::capacity`.
    pub capacity: u64,
    /// mJ: `PowerDef::cost`.
    pub cost: u64,
}

/// The properties `def` gives to a block of `kind`: a field left out takes the kind's
/// (`PowerKind::default_props`), or 0 for a block of no kind. Refused when a field is negative,
/// not a number or absurd, or when a battery, a Tesla coil or a rod would store nothing, or a
/// smelt or a dug block would cost nothing.
pub fn props_of(def: &PowerDef, kind: Option<PowerKind>) -> Result<PowerProps, String> {
    let base = kind.map(PowerKind::default_props).unwrap_or_default();
    let convert = |field: &str, value: Option<f32>, per_unit: u64, left_out: u64| {
        let Some(value) = value else {
            return Ok(left_out);
        };
        let mj = (f64::from(value) * per_unit as f64).round();
        if !value.is_finite() || value < 0.0 || mj > MAX_MJ {
            return Err(format!(
                "power: {field} {value}: it goes from 0 to {}",
                MAX_MJ / per_unit as f64
            ));
        }
        Ok(mj as u64)
    };
    let props = PowerProps {
        rate: convert("watts", def.watts, MJ_PER_TICK_PER_WATT, base.rate)?,
        capacity: convert("capacity", def.capacity, MJ_PER_KJ, base.capacity)?,
        cost: convert("cost", def.cost, MJ_PER_KJ, base.cost)?,
    };
    match kind {
        Some(kind @ (PowerKind::Battery | PowerKind::Tesla | PowerKind::Rod | PowerKind::Plug))
            if props.capacity == 0 =>
        {
            Err(format!(
                "power: capacity: a {kind:?} must store more than 0"
            ))
        }
        Some(kind @ (PowerKind::Induction | PowerKind::Drill)) if props.cost == 0 => Err(format!(
            "power: cost: a {kind:?}'s work must cost more than 0"
        )),
        _ => Ok(props),
    }
}

impl PowerKind {
    /// The properties of a block of this kind whose content gives none: the starting tuning of
    /// `docs/rfcs/electricity.md`, which `electricity.ron` repeats.
    pub fn default_props(self) -> PowerProps {
        let (watts, capacity_kj, cost_kj) = match self {
            Self::Cable | Self::Pole | Self::Breaker => (0, 0, 0),
            Self::Generator => (1500, 0, 0),
            Self::Solar => (150, 0, 0),
            Self::Wind => (1200, 0, 0),
            // a point of water
            Self::WaterWheel => (80, 0, 0),
            // a strike
            Self::Rod => (0, 500, 0),
            Self::Battery => (2000, 400, 0),
            Self::Induction => (800, 0, 4),
            Self::Drill => (2000, 0, 1),
            Self::Tesla => (2000, 2, 0),
            Self::Regenerator => (1000, 0, 0),
            Self::Motor => (1000, 0, 0),
            Self::IonThruster => (3000, 0, 0),
            // a plug's buffer
            Self::Plug => (4000, 8, 0),
            Self::Socket => (4000, 0, 0),
        };
        PowerProps {
            rate: watts * MJ_PER_TICK_PER_WATT,
            capacity: capacity_kj * MJ_PER_KJ,
            cost: cost_kj * MJ_PER_KJ,
        }
    }
}

impl BlockId {
    /// What the block makes, draws or stores: its content's `power:`, else its kind's, else
    /// nothing.
    pub fn power_props(self) -> PowerProps {
        self.props()
            .power
            .or_else(|| self.power().map(PowerKind::default_props))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::power::Role;

    #[test]
    fn a_watt_is_fifty_millijoules_a_tick_and_a_kilojoule_a_million() {
        let def = PowerDef {
            watts: Some(400.0),
            capacity: Some(200.0),
            cost: None,
        };
        let props = props_of(&def, None).unwrap();
        assert_eq!(props.rate, 400 * MJ_PER_TICK_PER_WATT);
        assert_eq!(props.capacity, 200 * MJ_PER_KJ);
        assert_eq!(props.cost, 0, "left out, on a block of no kind");
        // a joule a second: the 20 ticks of a second of a watt
        assert_eq!(MJ_PER_TICK_PER_WATT * crate::TICKS_PER_SECOND, 1000);
    }

    #[test]
    fn a_negative_or_absurd_power_is_refused() {
        let refused = [
            PowerDef {
                watts: Some(-1.0),
                ..Default::default()
            },
            PowerDef {
                watts: Some(f32::INFINITY),
                ..Default::default()
            },
            PowerDef {
                capacity: Some(f32::NAN),
                ..Default::default()
            },
            PowerDef {
                cost: Some(1e30),
                ..Default::default()
            },
        ];
        for def in refused {
            assert!(props_of(&def, None).is_err(), "{def:?}");
        }
    }

    #[test]
    fn a_field_left_out_takes_its_kinds_and_a_store_or_a_cost_of_nothing_is_refused() {
        for kind in [PowerKind::Battery, PowerKind::Induction] {
            let own = PowerDef {
                watts: Some(1.0),
                ..PowerDef::default()
            };
            let props = props_of(&own, Some(kind)).unwrap();
            assert_eq!(props.rate, MJ_PER_TICK_PER_WATT, "{kind:?}: its own");
            assert_eq!(props.capacity, kind.default_props().capacity, "{kind:?}");
            assert_eq!(props.cost, kind.default_props().cost, "{kind:?}");
        }
        // what a battery stores and an induction furnace's smelt divide by
        let no_store = PowerDef {
            capacity: Some(0.0),
            ..PowerDef::default()
        };
        assert!(props_of(&no_store, Some(PowerKind::Battery)).is_err());
        let free = PowerDef {
            cost: Some(0.0),
            ..PowerDef::default()
        };
        assert!(props_of(&free, Some(PowerKind::Induction)).is_err());
        assert!(props_of(&free, Some(PowerKind::Generator)).is_ok());
    }

    #[test]
    fn a_block_like_another_takes_its_power() {
        let lit = BlockId::LitCombustionGenerator.props().power;
        assert!(lit.is_some(), "the content's, through `like`");
        assert_eq!(lit, BlockId::CombustionGenerator.props().power);
        assert_eq!(
            BlockId::LitCombustionGenerator.power_props(),
            BlockId::CombustionGenerator.power_props()
        );
    }

    #[test]
    fn every_device_but_the_conductors_has_a_rate_or_a_capacity() {
        for id in BlockId::ENGINE {
            let Some(kind) = id.power() else {
                continue;
            };
            let props = id.power_props();
            if kind.role() == Role::Conductor {
                continue;
            }
            assert!(props.rate > 0 || props.capacity > 0, "{id:?}");
        }
    }
}
