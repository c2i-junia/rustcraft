//! Where the gravity pulls: down, as in the whole world, or toward one of the five other faces
//! of a cell, near a gravity crystal. Only six directions, so that a turned frame is a signed
//! permutation of the axes: swaps and sign flips, which the client and the server compute
//! exactly alike, and which keep a box aligned with the axes.

use bevy::math::{IVec3, Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// The direction the gravity pulls a body toward, named after the world's axes: north is -Z,
/// east is +X. `Down` is the world's own gravity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gravity {
    #[default]
    Down,
    Up,
    North,
    South,
    East,
    West,
}

impl Gravity {
    pub const ALL: [Self; 6] = [
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
        Self::East,
        Self::West,
    ];

    /// The unit step toward where it pulls.
    pub fn pull(self) -> IVec3 {
        match self {
            Self::Down => IVec3::NEG_Y,
            Self::Up => IVec3::Y,
            Self::North => IVec3::NEG_Z,
            Self::South => IVec3::Z,
            Self::East => IVec3::X,
            Self::West => IVec3::NEG_X,
        }
    }

    /// The gravity pulling along `step`, if it is one of the six unit steps.
    pub fn from_pull(step: IVec3) -> Option<Self> {
        Self::ALL.into_iter().find(|gravity| gravity.pull() == step)
    }

    /// The world's direction of the body's up: against the pull.
    pub fn up(self) -> Vec3 {
        -self.pull().as_vec3()
    }

    /// The gravity pulling the other way.
    pub fn opposite(self) -> Self {
        Self::from_pull(-self.pull()).unwrap_or_default()
    }

    /// From the turned frame, where up is +Y, to the world. Swaps and sign flips only: exact.
    pub fn to_world(self, v: Vec3) -> Vec3 {
        match self {
            Self::Down => v,
            Self::Up => Vec3::new(-v.x, -v.y, v.z),
            Self::East => Vec3::new(-v.y, v.x, v.z),
            Self::West => Vec3::new(v.y, -v.x, v.z),
            Self::South => Vec3::new(v.x, v.z, -v.y),
            Self::North => Vec3::new(v.x, -v.z, v.y),
        }
    }

    /// From the world to the turned frame, where up is +Y: the inverse of `to_world`.
    pub fn to_local(self, v: Vec3) -> Vec3 {
        match self {
            Self::Down => v,
            Self::Up => Vec3::new(-v.x, -v.y, v.z),
            Self::East => Vec3::new(v.y, -v.x, v.z),
            Self::West => Vec3::new(-v.y, v.x, v.z),
            Self::South => Vec3::new(v.x, -v.z, v.y),
            Self::North => Vec3::new(v.x, v.z, -v.y),
        }
    }

    /// The world cell of the cell `cell` of the turned frame: the one holding its points. An
    /// axis whose sign flips takes the cell `i` to `-i - 1`.
    pub fn cell_to_world(self, cell: IVec3) -> IVec3 {
        let world = self.to_world(cell.as_vec3() + 0.5) - 0.5;
        world.round().as_ivec3()
    }

    /// The cell of the turned frame of the world cell `cell`: the inverse of `cell_to_world`.
    pub fn cell_to_local(self, cell: IVec3) -> IVec3 {
        let local = self.to_local(cell.as_vec3() + 0.5) - 0.5;
        local.round().as_ivec3()
    }

    /// The rotation from the turned frame to the world.
    pub fn rotation(self) -> Quat {
        Quat::from_mat3(&Mat3::from_cols(
            self.to_world(Vec3::X),
            self.to_world(Vec3::Y),
            self.to_world(Vec3::Z),
        ))
    }

    /// The half size, in the world, of a box `width` wide and `height` high along this gravity.
    pub fn half_size(self, width: f32, height: f32) -> Vec3 {
        self.to_world(Vec3::new(width, height, width)).abs() / 2.0
    }
}

/// What pulls a body where it is: the way (`gravity`), and the weight, the share of the
/// world's gravity (`players::constants::GRAVITY`) it pulls with: 1 in the world and in a
/// gravity crystal's field, 0 in a weightless zone (`ZoneGravity::Weightless`). Derived from the
/// map at each step (`crystals::select_pull`), never saved nor sent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    pub gravity: Gravity,
    pub weight: f32,
}

impl Pull {
    /// The world's own: down, whole.
    pub const WORLD: Self = Self::full(Gravity::Down);

    /// A pull along `gravity` of the world's whole weight.
    pub const fn full(gravity: Gravity) -> Self {
        Self {
            gravity,
            weight: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_in_the_turned_frame_is_against_the_pull() {
        for gravity in Gravity::ALL {
            assert_eq!(gravity.to_world(Vec3::Y), gravity.up(), "{gravity:?}");
            assert_eq!(gravity.opposite().opposite(), gravity);
        }
    }

    #[test]
    fn the_frames_are_rotations_and_to_local_undoes_to_world() {
        let v = Vec3::new(0.25, -1.5, 3.75);
        for gravity in Gravity::ALL {
            assert_eq!(gravity.to_local(gravity.to_world(v)), v, "{gravity:?}");
            assert_eq!(gravity.to_world(gravity.to_local(v)), v, "{gravity:?}");
            let m = Mat3::from_quat(gravity.rotation());
            assert!((m.determinant() - 1.0).abs() < 1e-6, "{gravity:?}");
            assert!((gravity.rotation() * v - gravity.to_world(v)).length() < 1e-5);
        }
    }

    #[test]
    fn cells_map_to_the_cell_holding_their_points() {
        let cell = IVec3::new(3, -7, 12);
        let inside = cell.as_vec3() + Vec3::new(0.2, 0.7, 0.4);
        for gravity in Gravity::ALL {
            let world = gravity.cell_to_world(cell);
            assert_eq!(
                gravity.to_world(inside).floor().as_ivec3(),
                world,
                "{gravity:?}"
            );
            assert_eq!(gravity.cell_to_local(world), cell, "{gravity:?}");
        }
    }

    #[test]
    fn the_box_lies_along_the_pull() {
        assert_eq!(Gravity::Down.half_size(0.6, 1.8), Vec3::new(0.3, 0.9, 0.3));
        assert_eq!(Gravity::East.half_size(0.6, 1.8), Vec3::new(0.9, 0.3, 0.3));
        assert_eq!(Gravity::North.half_size(0.6, 1.8), Vec3::new(0.3, 0.3, 0.9));
    }
}
