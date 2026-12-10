//! The eruption: a volcano born in a field. Its cone swells self-similarly through the rise, a
//! crater at its top; at the peak a column of ash stands over it and pyroclastic flows roll down
//! sectors of its flanks. Everything here is a function of the spec and of the time, so that the
//! server (which lays the blocks) and the clients (which draw the column and the flows) agree.

use bevy::math::Vec2;

use super::{DisasterSpec, Phase};

/// The final shape of a volcano, in blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cone {
    /// From the ground it stands on to the rim of its crater.
    pub height: f32,
    pub base_radius: f32,
    pub crater_radius: f32,
    /// How deep the crater is below its rim.
    pub crater_depth: f32,
}

impl Cone {
    pub fn of(spec: &DisasterSpec) -> Self {
        let height = 16.0 + 8.0 * f32::from(spec.power);
        let base_radius = 1.8 * height;
        Self {
            height,
            base_radius,
            crater_radius: (0.16 * base_radius).max(4.0),
            crater_depth: (0.22 * height).min(12.0),
        }
    }

    /// How far around the vent ash falls and fires catch, in blocks.
    pub fn ash_radius(&self) -> f32 {
        self.base_radius * 2.2
    }

    /// How high the cone stands at `distance` from the vent when it has grown by `growth` (0 to
    /// 1), above the ground it was born on. It grows self-similarly: a small cone of the same
    /// shape that widens as it rises, so that it never lowers anywhere.
    pub fn height_at(&self, distance: f32, growth: f32) -> f32 {
        if growth <= 0.0 {
            return 0.0;
        }
        let x = distance / (self.base_radius * growth);
        if x >= 1.0 {
            return 0.0;
        }
        let rim = self.crater_radius / self.base_radius;
        let shape = if x >= rim {
            ((1.0 - x) / (1.0 - rim)).powf(1.3)
        } else {
            let depth = self.crater_depth / self.height;
            1.0 - depth * (1.0 - (x / rim) * (x / rim))
        };
        self.height * growth * shape
    }
}

/// How far the cone has grown at `seconds`, from 0 to 1: nothing during the omen, fast at the
/// opening then slower, whole at the peak.
pub fn growth(spec: &DisasterSpec, seconds: f32) -> f32 {
    match spec.phase_at(seconds) {
        Some((Phase::Omen, _)) => 0.0,
        Some((Phase::Rise, progress)) => 1.0 - (1.0 - progress).powf(1.6),
        Some(_) | None => 1.0,
    }
}

/// How high the column of ash and steam stands over the crater at `seconds`, in blocks above the
/// rim, and how strong it is (0 to 1): steam puffs during the omen, bursts while the cone grows,
/// a Plinian column at the peak, then it collapses into steam.
pub fn column(spec: &DisasterSpec, seconds: f32) -> (f32, f32) {
    let full = 160.0 + 50.0 * f32::from(spec.power);
    match spec.phase_at(seconds) {
        Some((Phase::Omen, progress)) => (12.0 + 18.0 * progress, 0.15 * progress),
        Some((Phase::Rise, progress)) => (40.0 + full * 0.4 * progress, 0.35 + 0.3 * progress),
        Some((Phase::Peak, progress)) => (full * (0.6 + 0.4 * (progress * 4.0).min(1.0)), 1.0),
        Some((Phase::Wane, progress)) => (full * (1.0 - 0.7 * progress), 1.0 - 0.6 * progress),
        Some((Phase::Scar, progress)) => (30.0 * (1.0 - progress), 0.3 * (1.0 - progress)),
        None => (0.0, 0.0),
    }
}

/// A pyroclastic flow: a burning cloud that rolls down one sector of the cone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surge {
    /// The way it rolls, a unit vector on the ground (x, z).
    pub direction: Vec2,
    /// The half-width of its sector, in radians.
    pub spread: f32,
    /// When it starts, in seconds since the disaster started.
    pub start: f32,
    /// How fast its front runs, in blocks per second.
    pub speed: f32,
    /// How far from the vent it stops, in blocks.
    pub reach: f32,
}

/// The pyroclastic flows of an eruption: one to three, at the peak.
pub fn surges(spec: &DisasterSpec) -> Vec<Surge> {
    let cone = Cone::of(spec);
    let count = 1 + usize::from(spec.power >= 3) + usize::from(spec.power >= 5);
    let peak = spec.phase_start(Phase::Peak);
    let length = spec.durations()[Phase::Peak as usize];
    (0..count)
        .map(|index| {
            let salt = 100 + index as u64 * 7;
            let angle = spec.unit(salt) * std::f32::consts::TAU;
            Surge {
                direction: Vec2::new(angle.cos(), angle.sin()),
                spread: 0.25 + 0.2 * spec.unit(salt + 1),
                start: peak + length * (0.15 + 0.6 * (index as f32 + spec.unit(salt + 2)) / 3.0),
                speed: 18.0 + 10.0 * spec.unit(salt + 3),
                reach: cone.base_radius * (1.3 + 0.6 * spec.unit(salt + 4)),
            }
        })
        .collect()
}

impl Surge {
    /// How far from the vent its front is at `seconds`, `None` before it starts or once it has
    /// stopped and settled (it lingers a few seconds at its reach).
    pub fn front(&self, seconds: f32) -> Option<f32> {
        let run = seconds - self.start;
        if run < 0.0 {
            return None;
        }
        let distance = run * self.speed;
        let linger = 6.0;
        (distance < self.reach + linger * self.speed).then_some(distance.min(self.reach))
    }

    /// Whether the point `offset` from the vent lies in its sector.
    pub fn covers(&self, offset: Vec2) -> bool {
        let distance = offset.length();
        distance > 0.0 && offset.dot(self.direction) / distance >= self.spread.cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::tests::spec;
    use crate::world::disasters::DisasterKind;

    #[test]
    fn the_cone_never_lowers_as_it_grows() {
        let cone = Cone::of(&spec(DisasterKind::Eruption, 5));
        for step in 0..cone.base_radius as i32 {
            let distance = step as f32;
            let mut last = 0.0;
            for growth in 1..=50 {
                let height = cone.height_at(distance, growth as f32 / 50.0);
                assert!(
                    height >= last - 1e-3,
                    "at {distance} the cone lowered from {last} to {height}"
                );
                last = height;
            }
        }
    }

    #[test]
    fn the_crater_is_lower_than_its_rim_and_the_flanks_fall_away() {
        let cone = Cone::of(&spec(DisasterKind::Eruption, 3));
        let rim = cone.height_at(cone.crater_radius, 1.0);
        assert!(cone.height_at(0.0, 1.0) < rim);
        assert!(cone.height_at(cone.base_radius * 0.6, 1.0) < rim);
        assert_eq!(cone.height_at(cone.base_radius, 1.0), 0.0);
    }

    #[test]
    fn a_stronger_eruption_raises_a_taller_cone() {
        let weak = Cone::of(&spec(DisasterKind::Eruption, 1));
        let strong = Cone::of(&spec(DisasterKind::Eruption, 5));
        assert!(strong.height > weak.height && strong.base_radius > weak.base_radius);
    }

    #[test]
    fn the_cone_is_whole_at_the_peak() {
        let spec = spec(DisasterKind::Eruption, 3);
        assert_eq!(growth(&spec, 1.0), 0.0);
        assert_eq!(growth(&spec, spec.phase_start(Phase::Peak) + 1.0), 1.0);
    }

    #[test]
    fn the_surges_roll_out_during_the_peak_and_stop_at_their_reach() {
        let spec = spec(DisasterKind::Eruption, 5);
        let peak = spec.phase_start(Phase::Peak);
        let wane = spec.phase_start(Phase::Wane);
        for surge in surges(&spec) {
            assert!(surge.start >= peak && surge.start < wane);
            assert!(surge.front(surge.start - 1.0).is_none());
            assert!(surge.front(surge.start + 1000.0).is_none());
            let late = surge.start + surge.reach / surge.speed + 1.0;
            assert_eq!(surge.front(late), Some(surge.reach));
            assert!(surge.covers(surge.direction * 10.0));
            assert!(!surge.covers(-surge.direction * 10.0));
        }
    }
}
