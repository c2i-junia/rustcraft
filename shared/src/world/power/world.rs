//! The world as the free producers read it (`docs/rfcs/electricity.md`, "Producing"): the sun
//! on a solar panel, the wind on a turbine's rotor, the water around a wheel. Pure functions of
//! the blocks, the weather, the tick and the place, which the client runs too, to turn the rotors
//! as the server makes them work (D7).
//!
//! What reads the blocks (the sky over a panel, a rotor's disk, the water around a wheel) is
//! read again at a slow cadence (`SKY_REFRESH_TICKS`, `ROTOR_CHECK_TICKS`), not each tick.

use std::f32::consts::TAU;

use bevy::math::{IVec3, Vec3};

use super::PowerKind;
use crate::world::liquid::{FALLING_LEVEL, MAX_FLOW_LEVEL};
use crate::world::signal::MAX_POWER;
use crate::world::{global_block_to_chunk_pos, splitmix64, BlockData, BlockId, ChunkMap};
use crate::world::{WeatherKind, SEA_LEVEL};
use crate::CHUNK_SIZE;

/// How often a solar panel looks at its sky again, in world ticks: 5 s.
pub const SKY_REFRESH_TICKS: u64 = 100;
/// How often a turbine's rotor and a wheel's water are looked at again, in world ticks: 2 s.
pub const ROTOR_CHECK_TICKS: u64 = 40;
/// The radius of a turbine's rotor, in blocks.
pub const ROTOR_RADIUS: i32 = 3;
/// The cells the blades sweep, at `(u, v)` steps from the hub across the rotor: those with
/// `u² + v²` up to this, the square of `ROTOR_RADIUS` blocks across and one less up, so that
/// blades longer than the radius (`ROTOR_RADIUS` and a little more) turn only through cells the
/// disk keeps free: a square of `2 * ROTOR_RADIUS + 1` without its corners.
const SWEPT: i32 = ROTOR_RADIUS * ROTOR_RADIUS + (ROTOR_RADIUS - 1) * (ROTOR_RADIUS - 1);
/// How far a gust takes the wind from its mean, each way, as a share of it.
pub const GUST: f32 = 0.2;
/// The ticks a gust takes to rise, fall and rise again: 30 s.
pub const GUST_PERIOD_TICKS: u64 = 600;
/// How far above the sea a turbine gets the whole wind, in blocks: none at the sea.
pub const WIND_FULL_HEIGHT: i32 = 64;
/// The most points of water a wheel scores: each of its 8 cells falling water.
pub const MAX_WATER_SCORE: u32 = 16;

/// What the sun gives a solar panel in `daylight` (0 to 15, `signal::daylight`) and `weather`,
/// from 0 to 1: all of it at noon under a clear sky (rain halves it, a storm quarters it), none at
/// night, nor without the sky over it.
pub fn sun_factor(daylight: u8, weather: WeatherKind, sees_sky: bool) -> f32 {
    if !sees_sky {
        return 0.0;
    }
    let sun = f32::from(daylight.min(MAX_POWER)) / f32::from(MAX_POWER);
    sun * match weather {
        WeatherKind::Clear => 1.0,
        WeatherKind::Rain => 0.5,
        WeatherKind::Thunder => 0.25,
    }
}

/// What the sun gives a solar panel in the Void (`in_the_void`) that sees the sky, whatever the
/// daylight and the weather (`docs/rfcs/electricity-aboard.md`, A5): no night, no weather, and
/// twice the noon sun of the ground.
pub const VOID_SUN_FACTOR: f32 = 2.0;

/// Whether `at` is in the Void of `world`: at or above its vault's `void_bottom`, where it has no
/// air left (`ChunkMap::air_at`), but on a planet with air. Never in a world without a vault.
pub fn in_the_void(world: &ChunkMap, at: Vec3) -> bool {
    world.air_at(at) <= 0.0
}

/// What the wind gives a turbine at `pos` in `weather` at the world tick `tick`, about 0 to 1.4:
/// none at the sea's height or under it, rising to the whole of it `WIND_FULL_HEIGHT` above;
/// more in rain, most in a storm; and a slow `gust` either way.
pub fn wind_factor(pos: IVec3, weather: WeatherKind, tick: u64) -> f32 {
    let height = ((pos.y - SEA_LEVEL) as f32 / WIND_FULL_HEIGHT as f32).clamp(0.0, 1.0);
    let weather = match weather {
        WeatherKind::Clear => 0.6,
        WeatherKind::Rain => 0.9,
        WeatherKind::Thunder => 1.2,
    };
    height * weather * gust(tick, pos)
}

/// The gust at `pos` at the world tick `tick`: within `1 ± GUST`, swinging smoothly once each
/// `GUST_PERIOD_TICKS`, each column of the world at a phase of its own, so that the turbines of
/// a farm do not swing as one, and those of a column do.
pub fn gust(tick: u64, pos: IVec3) -> f32 {
    let column = (u64::from(pos.x as u32) << 32) | u64::from(pos.z as u32);
    let phase = (splitmix64(column) % 1000) as f32 / 1000.0;
    let into = (tick % GUST_PERIOD_TICKS) as f32 / GUST_PERIOD_TICKS as f32;
    1.0 + GUST * ((into + phase) * TAU).sin()
}

/// The two steps across `facing`: along them lie a rotor's disk and a wheel's cells.
fn across(facing: IVec3) -> (IVec3, IVec3) {
    if facing.y != 0 {
        (IVec3::X, IVec3::Z)
    } else {
        (IVec3::new(facing.z, 0, -facing.x), IVec3::Y)
    }
}

/// How much the water around the wheel whose axle is at `axle`, along `facing`, turns it: of the
/// 8 cells around the axle across it, each of flowing water scores 1, each of falling water 2;
/// still water (a source) scores nothing. `MAX_WATER_SCORE` at most.
pub fn water_score(world: &ChunkMap, axle: IVec3, facing: IVec3) -> u32 {
    let (side, up) = across(facing);
    let mut score = 0;
    for u in -1..=1 {
        for v in -1..=1 {
            if (u, v) == (0, 0) {
                continue;
            }
            let Some(block) = world.get_block(axle + side * u + up * v) else {
                continue;
            };
            if block.id != BlockId::Water {
                continue;
            }
            score += match block.level {
                1..=MAX_FLOW_LEVEL => 1,
                FALLING_LEVEL => 2,
                _ => 0,
            };
        }
    }
    score.min(MAX_WATER_SCORE)
}

/// The cells of the rotor of the turbine at `nacelle`, facing `facing`: the disk its blades
/// sweep (`SWEPT`) across it, centred on the cell ahead of it.
pub fn rotor_disk(nacelle: IVec3, facing: IVec3) -> impl Iterator<Item = IVec3> {
    let (side, up) = across(facing);
    let hub = nacelle + facing;
    let r = ROTOR_RADIUS;
    (-r..=r)
        .flat_map(move |u| (-r..=r).map(move |v| (u, v)))
        .filter(move |&(u, v)| u * u + v * v <= SWEPT)
        .map(move |(u, v)| hub + side * u + up * v)
}

/// Whether the rotor of the turbine at `nacelle`, facing `facing`, cannot turn: a block that is
/// not replaceable stands in its disk (`rotor_disk`), or the disk of another turbine near it
/// shares a cell with it. A cell of a chunk not loaded is free.
pub fn rotor_blocked(world: &ChunkMap, nacelle: IVec3, facing: IVec3) -> bool {
    let disk: Vec<IVec3> = rotor_disk(nacelle, facing).collect();
    let taken = disk.iter().any(|&cell| {
        world
            .get_block(cell)
            .is_some_and(|block| !block.id.is_replaceable())
    });
    if taken {
        return true;
    }
    // another turbine's hub within twice the radius of this one's, its nacelle a cell further
    let hub = nacelle + facing;
    let reach = IVec3::splat(2 * ROTOR_RADIUS + 1);
    turbines_in(world, hub - reach, hub + reach)
        .into_iter()
        .filter(|&(other, _)| other != nacelle)
        .any(|(other, block)| {
            rotor_disk(other, block.direction.offset()).any(|cell| disk.contains(&cell))
        })
}

/// The wind turbines between `low` and `high`, both included, looking only at the chunks whose
/// palette may hold one.
fn turbines_in(world: &ChunkMap, low: IVec3, high: IVec3) -> Vec<(IVec3, BlockData)> {
    let is_turbine = |block: Option<&BlockData>| {
        block.is_some_and(|block| block.id.power() == Some(PowerKind::Wind))
    };
    let (first, last) = (
        global_block_to_chunk_pos(&low),
        global_block_to_chunk_pos(&high),
    );
    let mut found = Vec::new();
    for cx in first.x..=last.x {
        for cy in first.y..=last.y {
            for cz in first.z..=last.z {
                let chunk_pos = IVec3::new(cx, cy, cz);
                let Some(chunk) = world
                    .chunk(chunk_pos)
                    .filter(|chunk| chunk.may_hold(is_turbine))
                else {
                    continue;
                };
                let base = chunk_pos * CHUNK_SIZE;
                let (from, to) = (low.max(base), high.min(base + IVec3::splat(CHUNK_SIZE - 1)));
                // read in the chunk, not through the map of chunks for each cell
                for x in from.x..=to.x {
                    for y in from.y..=to.y {
                        for z in from.z..=to.z {
                            let pos = IVec3::new(x, y, z);
                            if let Some(&block) =
                                chunk.get(pos - base).filter(|b| is_turbine(Some(b)))
                            {
                                found.push((pos, block));
                            }
                        }
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::liquid::SOURCE_LEVEL;
    use crate::world::signal::daylight;
    use crate::world::BlockDirection;
    use crate::DAY_DURATION_IN_TICKS;

    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31))
    }

    #[test]
    fn a_panel_makes_nothing_at_night_or_under_a_roof_and_most_at_noon() {
        let day: Vec<u8> = (0..DAY_DURATION_IN_TICKS)
            .step_by(20)
            .map(daylight)
            .collect();
        let (night, noon) = (*day.iter().min().unwrap(), *day.iter().max().unwrap());
        assert_eq!(sun_factor(night, WeatherKind::Clear, true), 0.0);
        assert_eq!(sun_factor(noon, WeatherKind::Clear, false), 0.0, "a roof");
        let best = sun_factor(noon, WeatherKind::Clear, true);
        assert!(best > 0.0);
        for &light in &day {
            for weather in WeatherKind::ALL {
                for sky in [true, false] {
                    assert!(sun_factor(light, weather, sky) <= best);
                }
            }
        }
        // the morning rises toward noon
        let dawn = day.iter().copied().find(|&light| light > 0).unwrap();
        assert!(sun_factor(dawn, WeatherKind::Clear, true) > 0.0);
        assert!(sun_factor(dawn, WeatherKind::Clear, true) < best);
    }

    #[test]
    fn a_panel_makes_less_in_rain_than_in_clear_weather() {
        let noon = MAX_POWER;
        let sun = |weather| sun_factor(noon, weather, true);
        assert!(sun(WeatherKind::Rain) < sun(WeatherKind::Clear));
        assert!(sun(WeatherKind::Thunder) < sun(WeatherKind::Rain));
        assert!(sun(WeatherKind::Thunder) > 0.0);
    }

    #[test]
    fn a_turbine_higher_up_makes_more_and_one_at_sea_level_nothing() {
        let at = |y: i32| IVec3::new(5, y, -3);
        for tick in [0, 123, 4_567, 1_000_000] {
            for weather in WeatherKind::ALL {
                let wind = |y: i32| wind_factor(at(y), weather, tick);
                assert_eq!(wind(SEA_LEVEL), 0.0);
                assert_eq!(wind(SEA_LEVEL - 20), 0.0, "under the sea's height");
                assert!(wind(SEA_LEVEL + WIND_FULL_HEIGHT / 4) > 0.0);
                assert!(wind(SEA_LEVEL + WIND_FULL_HEIGHT / 2) > wind(SEA_LEVEL + 1));
                assert!(
                    wind(SEA_LEVEL + WIND_FULL_HEIGHT) > wind(SEA_LEVEL + WIND_FULL_HEIGHT / 2)
                );
                // no more above the full height
                assert_eq!(
                    wind(SEA_LEVEL + WIND_FULL_HEIGHT),
                    wind(SEA_LEVEL + 3 * WIND_FULL_HEIGHT)
                );
            }
        }
    }

    #[test]
    fn a_turbine_makes_more_in_a_storm_than_in_clear_weather() {
        let at = IVec3::new(-7, SEA_LEVEL + WIND_FULL_HEIGHT, 11);
        for tick in [0, 77, 9_999] {
            let wind = |weather| wind_factor(at, weather, tick);
            assert!(wind(WeatherKind::Rain) > wind(WeatherKind::Clear));
            assert!(wind(WeatherKind::Thunder) > wind(WeatherKind::Rain));
        }
    }

    #[test]
    fn the_gust_stays_within_its_bounds_and_moves_slowly() {
        let places = [
            IVec3::ZERO,
            IVec3::new(17, 80, -230),
            IVec3::new(-5_000, 3, 9),
        ];
        for pos in places {
            let gusts: Vec<f32> = (0..2 * GUST_PERIOD_TICKS)
                .map(|tick| gust(tick, pos))
                .collect();
            let (low, high) = gusts
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), &g| (l.min(g), h.max(g)));
            assert!(
                low >= 1.0 - GUST - 1e-4 && high <= 1.0 + GUST + 1e-4,
                "{pos}"
            );
            assert!(high - low > GUST, "{pos}: it swings");
            let step = gusts
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            assert!(step < GUST / 20.0, "{pos}: a tick moves it {step}");
        }
        // far into a world too
        let late = u64::MAX - 3 * GUST_PERIOD_TICKS;
        assert!((gust(late, IVec3::ZERO) - 1.0).abs() <= GUST + 1e-4);
        // the turbines of a farm swing each in its time
        let phases: std::collections::HashSet<u32> = (0..8)
            .map(|x| gust(0, IVec3::new(x * 9, 70, 0)).to_bits())
            .collect();
        assert!(phases.len() > 1);
    }

    /// A world with water at `level` in the `cells` of the 8 across a wheel at `axle` facing
    /// `facing`.
    fn wheel_in_water(axle: IVec3, facing: IVec3, level: u8, cells: usize) -> ChunkMap {
        let mut world = world();
        let (side, up) = across(facing);
        let around = [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ];
        for &(u, v) in around.iter().take(cells) {
            let water = BlockData {
                level,
                ..BlockData::new(BlockId::Water, BlockDirection::Front)
            };
            world.set_block(axle + side * u + up * v, water);
        }
        world
    }

    #[test]
    fn falling_water_turns_a_wheel_more_than_flowing_water_and_still_water_not_at_all() {
        let axle = IVec3::new(2, 4, 2);
        for facing in [IVec3::NEG_Z, IVec3::X] {
            let score = |level, cells| {
                water_score(&wheel_in_water(axle, facing, level, cells), axle, facing)
            };
            assert_eq!(score(SOURCE_LEVEL, 8), 0, "still water");
            let flowing = score(MAX_FLOW_LEVEL / 2, 8);
            assert!(flowing > 0);
            assert!(score(FALLING_LEVEL, 8) > flowing);
            assert!(score(FALLING_LEVEL, 8) <= MAX_WATER_SCORE);
            // more cells in the stream, more turn
            assert!(score(MAX_FLOW_LEVEL / 2, 3) < flowing);
            assert!(score(MAX_FLOW_LEVEL / 2, 3) > 0);
        }
        // water along the axle, before and behind the wheel, turns nothing
        let mut world = world();
        for step in [IVec3::NEG_Z, IVec3::Z] {
            let water = BlockData {
                level: FALLING_LEVEL,
                ..BlockData::new(BlockId::Water, BlockDirection::Front)
            };
            world.set_block(axle + step, water);
        }
        assert_eq!(water_score(&world, axle, IVec3::NEG_Z), 0);
        assert!(water_score(&world, axle, IVec3::X) > 0, "across this one");
    }

    fn turbine(world: &mut ChunkMap, at: IVec3, direction: BlockDirection) {
        world.set_block(at, BlockData::new(BlockId::WindTurbine, direction));
    }

    #[test]
    fn a_rotor_with_a_block_in_its_disk_is_blocked() {
        let nacelle = IVec3::new(0, 8, 0);
        let facing = BlockDirection::Front.offset();
        let mut world = world();
        turbine(&mut world, nacelle, BlockDirection::Front);
        assert!(!rotor_blocked(&world, nacelle, facing));
        let hub = nacelle + facing;
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        // behind the nacelle, and past the disk's rim, a block is in no way
        world.set_block(nacelle - facing, stone);
        world.set_block(hub + IVec3::new(ROTOR_RADIUS, ROTOR_RADIUS, 0), stone);
        world.set_block(hub + facing, stone);
        assert!(!rotor_blocked(&world, nacelle, facing));
        // a block at the tip of a blade stops it
        let mut tip = world.clone();
        tip.set_block(hub + IVec3::Y * ROTOR_RADIUS, stone);
        assert!(rotor_blocked(&tip, nacelle, facing));
        // and one at the hub
        let mut centre = world.clone();
        centre.set_block(hub, stone);
        assert!(rotor_blocked(&centre, nacelle, facing));
        // the blades sweep past the cells of the radius, between the axes
        let side = IVec3::new(facing.z, 0, -facing.x);
        let mut swept = world.clone();
        swept.set_block(
            hub + side * (ROTOR_RADIUS - 1) + IVec3::Y * ROTOR_RADIUS,
            stone,
        );
        assert!(rotor_blocked(&swept, nacelle, facing));
    }

    #[test]
    fn two_turbines_whose_disks_overlap_block_each_other() {
        let a = IVec3::new(0, 8, 0);
        let facing = BlockDirection::Front.offset();
        let side = IVec3::X;
        // side by side, the tips of their blades in the same cell
        let mut close = world();
        let b = a + side * (2 * ROTOR_RADIUS);
        turbine(&mut close, a, BlockDirection::Front);
        turbine(&mut close, b, BlockDirection::Front);
        assert!(rotor_blocked(&close, a, facing));
        assert!(rotor_blocked(&close, b, facing));
        // a cell further apart, both turn
        let mut apart = world();
        let c = a + side * (2 * ROTOR_RADIUS + 1);
        turbine(&mut apart, a, BlockDirection::Front);
        turbine(&mut apart, c, BlockDirection::Front);
        assert!(!rotor_blocked(&apart, a, facing));
        assert!(!rotor_blocked(&apart, c, facing));
        // one turned across the other, whose disk its own crosses
        let mut crossed = world();
        let d = a + facing + side * 2;
        turbine(&mut crossed, a, BlockDirection::Front);
        turbine(&mut crossed, d, BlockDirection::Right);
        assert!(rotor_blocked(&crossed, a, facing));
        assert!(rotor_blocked(&crossed, d, BlockDirection::Right.offset()));
        // in one plane, apart along both axes, the tips of their blades meet between them
        let mut diagonal = world();
        let e = a + side * (ROTOR_RADIUS + 1) + IVec3::Y * (ROTOR_RADIUS + 2);
        turbine(&mut diagonal, a, BlockDirection::Front);
        turbine(&mut diagonal, e, BlockDirection::Front);
        assert!(rotor_blocked(&diagonal, a, facing));
        assert!(rotor_blocked(&diagonal, e, facing));
    }
}
