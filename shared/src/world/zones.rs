//! The zones a worldgen mod declares (the mod API's `zone`): vertical cylinders, each with a
//! gravity of its own where no gravity crystal's field holds a body, a reach that shows the
//! chunks in it from inside it as a sky well's, and a look (the light of what nothing lights,
//! and a backdrop where no chunk is drawn). The server asks them at load and sends them with
//! the sky wells; the client and the server read them alike. For each of the three, the first
//! zone of the list holding a point that has one gives it.

use std::sync::Arc;

use bevy::math::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::gravity::Gravity;

/// A zone: the cells whose centres are within `radius` of the centre of the column `centre`
/// (`(x - cx)² + (z - cz)² < radius²`), from `bottom` to `top`, both included.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub centre: IVec2,
    pub radius: u32,
    pub bottom: i32,
    pub top: i32,
    /// The gravity of a body whose centre is in it, out of every crystal's field.
    pub gravity: Option<Gravity>,
    /// Whether its chunks are reached as a sky well's from inside it (`WellColumns::at_height`).
    pub reach: bool,
    pub look: Option<ZoneLook>,
}

/// How a zone looks to a camera inside it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ZoneLook {
    /// The colour of the light of what nothing lights, a cave's light (`CAVE_LIGHT_COLOR` in
    /// `chunk.wgsl`), and its brightness as a share of a cave's.
    pub light: [u8; 3],
    pub brightness: f32,
    /// The backdrop where no chunk is drawn, toward +y and toward -y, and its fog.
    pub above: [u8; 3],
    pub below: [u8; 3],
}

impl ZoneLook {
    /// The colour `rgb` (`0xRRGGBB`) as bytes.
    pub fn rgb(rgb: u32) -> [u8; 3] {
        [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
    }
}

impl Zone {
    /// Whether the cell `cell` is in it.
    pub fn holds_cell(&self, cell: IVec3) -> bool {
        if cell.y < self.bottom || cell.y > self.top {
            return false;
        }
        // from the centre of the column `centre` to the cell's, exactly
        let dx = i64::from(cell.x) - i64::from(self.centre.x);
        let dz = i64::from(cell.z) - i64::from(self.centre.y);
        let r = i64::from(self.radius);
        dx * dx + dz * dz < r * r
    }

    /// Whether the point `point` is in it, by the cell it is in.
    pub fn holds(&self, point: Vec3) -> bool {
        self.holds_cell(point.floor().as_ivec3())
    }

    /// How far inside it `point` is, in blocks: the distance to its nearest side, its top or
    /// its bottom; 0 or less outside.
    pub fn depth_of(&self, point: Vec3) -> f32 {
        let across = point.truncate().with_y(point.z) - (self.centre.as_vec2() + 0.5);
        let side = self.radius as f32 - across.length();
        let up = self.top as f32 + 1.0 - point.y;
        let down = point.y - self.bottom as f32;
        side.min(up).min(down)
    }

    /// The chunk columns it meets, along x and z, in chunks.
    pub fn chunk_columns(&self) -> impl Iterator<Item = IVec2> + '_ {
        let size = crate::CHUNK_SIZE;
        let r = self.radius as i32;
        let (low, high) = (
            (self.centre - r).div_euclid(IVec2::splat(size)),
            (self.centre + r).div_euclid(IVec2::splat(size)),
        );
        (low.x..=high.x)
            .flat_map(move |x| (low.y..=high.y).map(move |z| IVec2::new(x, z)))
            .filter(move |column| {
                // the nearest point of the column to the centre
                let min = *column * size;
                let near = self.centre.clamp(min, min + (size - 1));
                (near - self.centre).as_i64vec2().length_squared() <= i64::from(r) * i64::from(r)
            })
    }
}

/// The zones of a world, as `ChunkMap` holds them: none until the server or the client sets
/// them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zones(Arc<[Zone]>);

impl Zones {
    pub fn new(zones: Vec<Zone>) -> Self {
        Self(zones.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn all(&self) -> &[Zone] {
        &self.0
    }

    /// The gravity the zones give a body whose centre is at `point`: that of the first zone
    /// holding it that has one, none out of them.
    pub fn gravity(&self, point: Vec3) -> Option<Gravity> {
        if self.0.is_empty() {
            return None;
        }
        let cell = point.floor().as_ivec3();
        self.0
            .iter()
            .find(|zone| zone.gravity.is_some() && zone.holds_cell(cell))
            .and_then(|zone| zone.gravity)
    }

    /// The look of the first zone holding `point` that has one, with how far inside it the
    /// point is (`Zone::depth_of`).
    pub fn look(&self, point: Vec3) -> Option<(ZoneLook, f32)> {
        self.0.iter().find_map(|zone| {
            let look = zone.look?;
            zone.holds(point).then(|| (look, zone.depth_of(point)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(gravity: Option<Gravity>, radius: u32) -> Zone {
        Zone {
            centre: IVec2::new(10, -4),
            radius,
            bottom: -620,
            top: -392,
            gravity,
            reach: false,
            look: None,
        }
    }

    #[test]
    fn a_zone_holds_the_cells_whose_centres_are_within_its_radius_and_heights() {
        let z = zone(None, 3);
        assert!(z.holds_cell(IVec3::new(10, -500, -4)));
        assert!(z.holds_cell(IVec3::new(12, -392, -4)));
        assert!(z.holds_cell(IVec3::new(8, -620, -4)));
        // 2 < 3 out, 3 is not within
        assert!(!z.holds_cell(IVec3::new(13, -500, -4)));
        assert!(!z.holds_cell(IVec3::new(7, -500, -4)));
        assert!(!z.holds_cell(IVec3::new(10, -391, -4)));
        assert!(!z.holds_cell(IVec3::new(10, -621, -4)));
        // the corner (12, -2): 2² + 2² = 8 < 9, (12, -1): 2² + 3² = 13 > 9
        assert!(z.holds_cell(IVec3::new(12, -500, -2)));
        assert!(!z.holds_cell(IVec3::new(12, -500, -1)));
        // by the cell a point is in: -391.5 is in the cell -392
        assert!(!z.holds(Vec3::new(10.9, -390.5, -3.2)));
        assert!(z.holds(Vec3::new(10.9, -391.5, -3.2)));
    }

    #[test]
    fn the_first_zone_with_a_gravity_gives_it() {
        let window = zone(Some(Gravity::Down), 3);
        let forest = Zone {
            centre: IVec2::new(0, 0),
            ..zone(Some(Gravity::Up), 100)
        };
        let look = Zone {
            look: Some(ZoneLook {
                light: [10, 80, 40],
                brightness: 1.5,
                above: [0, 0, 0],
                below: [200, 255, 240],
            }),
            ..zone(None, 400)
        };
        let zones = Zones::new(vec![look, window, forest]);
        assert_eq!(
            zones.gravity(Vec3::new(10.5, -400.0, -3.5)),
            Some(Gravity::Down)
        );
        assert_eq!(
            zones.gravity(Vec3::new(30.5, -400.0, -3.5)),
            Some(Gravity::Up)
        );
        assert_eq!(zones.gravity(Vec3::new(30.5, -300.0, -3.5)), None);
        assert_eq!(zones.gravity(Vec3::new(130.5, -400.0, -3.5)), None);
        assert_eq!(Zones::default().gravity(Vec3::ZERO), None);
        let (_, depth) = zones
            .look(Vec3::new(10.0, -395.0, -4.0))
            .expect("in the look's zone");
        assert!((depth - 4.0).abs() < 1e-3, "{depth}");
        assert!(zones.look(Vec3::new(10.0, -390.0, -4.0)).is_none());
    }

    #[test]
    fn the_chunk_columns_of_a_zone_are_those_it_meets() {
        let z = Zone {
            centre: IVec2::new(0, 0),
            ..zone(None, 20)
        };
        let columns: Vec<IVec2> = z.chunk_columns().collect();
        assert!(columns.contains(&IVec2::new(0, 0)));
        assert!(columns.contains(&IVec2::new(-2, -1)));
        assert!(columns.contains(&IVec2::new(1, 0)));
        // the corner column (1, 1) starts at (16, 16), 22.6 away
        assert!(!columns.contains(&IVec2::new(1, 1)));
        assert!(!columns.contains(&IVec2::new(2, 0)));
    }
}
