//! The geometry of the Architect's gestures: the box a drawing spans as the aim moves over the
//! plane of its first face, the side of a box the aim points at, and where a paste or a stack
//! lands. Pure functions of cells and rays, tested here.

use bevy::prelude::*;
use shared::world::world_edit::EditBox;

/// How far the aim reaches over the plane of a drawing, in blocks.
pub const PLANE_REACH: f32 = 256.0;

/// What a drawing makes once its second click lands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// Puts the block in hand in front of the face clicked (right button).
    Build,
    /// Empties the blocks behind the face clicked (left button).
    Carve,
    /// Selects the blocks behind the face clicked, changing none (Alt and a button).
    Select,
}

impl Tool {
    /// Whether the drawing starts on the cell in front of the face clicked, the empty one a
    /// placed block would take, rather than on the block clicked.
    fn in_front(self) -> bool {
        self == Tool::Build
    }

    /// The way the wheel turned up thickens the drawing: out of the face to build and to
    /// select what stands on it, into it to carve.
    pub fn grows(self) -> i32 {
        match self {
            Tool::Build | Tool::Select => 1,
            Tool::Carve => -1,
        }
    }
}

/// A drawing under way: its first corner set by a click, its second following the aim over the
/// plane of the face clicked, and its thickness set by the wheel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Drawing {
    pub tool: Tool,
    /// The first corner.
    pub anchor: IVec3,
    /// The face clicked: a unit step out of it.
    pub normal: IVec3,
    /// The second corner, in the layer of the anchor.
    pub corner: IVec3,
    /// The layer of the far side along `normal`, the anchor's being 0.
    pub far: i32,
}

impl Drawing {
    /// A drawing started by a click on the face `normal` of the block `hit`.
    pub fn start(tool: Tool, hit: IVec3, normal: IVec3) -> Self {
        let anchor = if tool.in_front() { hit + normal } else { hit };
        Self {
            tool,
            anchor,
            normal,
            corner: anchor,
            far: 0,
        }
    }

    /// The box drawn so far.
    pub fn area(&self) -> EditBox {
        let base = EditBox::new(self.anchor, self.corner);
        let far = base.moved(self.normal * self.far);
        EditBox::new(base.min.min(far.min), base.max.max(far.max))
    }

    /// Moves the second corner where the ray from `origin` toward `direction` meets the plane
    /// of the face clicked; a ray along the plane, away from it or too far keeps it.
    pub fn aim(&mut self, origin: Vec3, direction: Vec3) {
        if let Some(cell) = self.cell_on_plane(origin, direction) {
            self.corner = cell;
        }
    }

    /// The cell of the anchor's layer the ray points at over the plane of the face clicked.
    fn cell_on_plane(&self, origin: Vec3, direction: Vec3) -> Option<IVec3> {
        let normal = self.normal.as_vec3();
        // the face lies half a block from the centre of the block clicked
        let hit = if self.tool.in_front() {
            self.anchor - self.normal
        } else {
            self.anchor
        };
        let on_face = hit.as_vec3() + Vec3::splat(0.5) + normal * 0.5;
        let along = direction.dot(normal);
        if along.abs() < 1e-4 {
            return None;
        }
        let t = (on_face - origin).dot(normal) / along;
        if !(0.0..=PLANE_REACH).contains(&t) {
            return None;
        }
        let point = origin + direction * t;
        // half a block into the anchor's layer, off the face
        let side = if self.tool.in_front() { 0.5 } else { -0.5 };
        let mut cell = (point + normal * side).floor().as_ivec3();
        let axis = normal_axis(self.normal);
        cell[axis] = self.anchor[axis];
        Some(cell)
    }

    /// Thickens the drawing by `steps` notches of the wheel: up grows it the tool's way.
    pub fn thicken(&mut self, steps: i32) {
        self.far += steps * self.tool.grows();
    }
}

/// The axis a unit step goes along: 0 for x, 1 for y, 2 for z.
pub fn normal_axis(normal: IVec3) -> usize {
    if normal.x != 0 {
        0
    } else if normal.y != 0 {
        1
    } else {
        2
    }
}

/// Where the ray from `origin` toward `direction` (normalised) enters `area`, within `reach`:
/// the distance and the side it enters through, as a unit step out of the box. From inside, the
/// side it leaves through: the wheel pushes the side the player faces.
pub fn aimed_side(
    area: &EditBox,
    origin: Vec3,
    direction: Vec3,
    reach: f32,
) -> Option<(f32, IVec3)> {
    let low = area.min.as_vec3();
    let high = (area.max + IVec3::ONE).as_vec3();
    let mut enter = (f32::NEG_INFINITY, 0usize);
    let mut leave = (f32::INFINITY, 0usize);
    for axis in 0..3 {
        if direction[axis].abs() < 1e-6 {
            if origin[axis] < low[axis] || origin[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let a = (low[axis] - origin[axis]) / direction[axis];
        let b = (high[axis] - origin[axis]) / direction[axis];
        let (near, far) = (a.min(b), a.max(b));
        if near > enter.0 {
            enter = (near, axis);
        }
        if far < leave.0 {
            leave = (far, axis);
        }
    }
    if enter.0 > leave.0 || leave.0 < 0.0 {
        return None;
    }
    let side = |axis: usize, sign: f32| {
        let mut step = IVec3::ZERO;
        step[axis] = sign as i32;
        step
    };
    if enter.0 >= 0.0 {
        let axis = enter.1;
        (enter.0 <= reach).then(|| (enter.0, side(axis, -direction[axis].signum())))
    } else {
        let axis = leave.1;
        Some((leave.0, side(axis, direction[axis].signum())))
    }
}

/// The size of the box a clipboard of `size` fills turned `turns` quarters: x and z swapped by
/// an odd turn, as the server places it.
pub fn turned_size(size: IVec3, turns: u8) -> IVec3 {
    if turns % 2 == 1 {
        IVec3::new(size.z, size.y, size.x)
    } else {
        size
    }
}

/// The box a paste of a clipboard of `size` turned `turns` quarters fills, standing on the cell
/// `cell` with its middle: what the paste's ghost shows and where its order puts it.
pub fn paste_area(cell: IVec3, size: IVec3, turns: u8) -> EditBox {
    let extent = turned_size(size, turns);
    let min = cell - IVec3::new(extent.x / 2, 0, extent.z / 2);
    EditBox::new(min, min + extent - IVec3::ONE)
}

/// The unit step along the axis `look` goes the most along: where a stack repeats its box.
pub fn dominant_step(look: Vec3) -> IVec3 {
    let abs = look.abs();
    let axis = if abs.x >= abs.y && abs.x >= abs.z {
        0
    } else if abs.y >= abs.z {
        1
    } else {
        2
    };
    let mut step = IVec3::ZERO;
    step[axis] = if look[axis] < 0.0 { -1 } else { 1 };
    step
}

/// The boxes of a stack of `area` repeated `count` times toward `step`, as the server lays them.
pub fn stack_copies(area: &EditBox, step: IVec3, count: u16) -> impl Iterator<Item = EditBox> + '_ {
    let size = area.size();
    (1..=i32::from(count)).map(move |k| area.moved(step * size * k))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ray from `from` through the centre of the cell `at`.
    fn ray(from: Vec3, at: IVec3) -> (Vec3, Vec3) {
        (from, (at.as_vec3() + Vec3::splat(0.5) - from).normalize())
    }

    #[test]
    fn building_on_the_ground_draws_on_the_layer_above_the_cells_the_aim_crosses() {
        // the top of the ground block at (0, 0, 0) is clicked
        let mut drawing = Drawing::start(Tool::Build, IVec3::ZERO, IVec3::Y);
        assert_eq!(drawing.area(), EditBox::new(IVec3::Y, IVec3::Y));
        // the eye stands above, the aim reaches the top of the ground block at (6, 0, 4)
        let eye = Vec3::new(0.5, 3.0, 0.5);
        let top = Vec3::new(6.5, 1.0, 4.5);
        drawing.aim(eye, (top - eye).normalize());
        assert_eq!(drawing.area(), EditBox::new(IVec3::Y, IVec3::new(6, 1, 4)));
    }

    #[test]
    fn carving_draws_on_the_blocks_clicked_and_the_wheel_digs_into_them() {
        let mut drawing = Drawing::start(Tool::Carve, IVec3::ZERO, IVec3::Y);
        let eye = Vec3::new(0.5, 4.0, 0.5);
        let (origin, direction) = ray(eye, IVec3::new(-3, 0, 2));
        drawing.aim(origin, direction);
        assert_eq!(
            drawing.area(),
            EditBox::new(IVec3::new(-3, 0, 0), IVec3::new(0, 0, 2))
        );
        drawing.thicken(2);
        let area = drawing.area();
        assert_eq!(area.min.y, -2, "dug down");
        assert_eq!(area.max.y, 0);
    }

    #[test]
    fn the_wheel_raises_a_build_and_lowered_past_its_layer_reaches_into_the_ground() {
        let mut drawing = Drawing::start(Tool::Build, IVec3::ZERO, IVec3::Y);
        drawing.thicken(3);
        assert_eq!(drawing.area(), EditBox::new(IVec3::Y, IVec3::new(0, 4, 0)));
        drawing.thicken(-4);
        assert_eq!(drawing.area(), EditBox::new(IVec3::ZERO, IVec3::Y));
    }

    #[test]
    fn a_wall_is_drawn_on_the_plane_of_a_side_face() {
        // the east face of the block at (0, 0, 0)
        let mut drawing = Drawing::start(Tool::Build, IVec3::ZERO, IVec3::X);
        let eye = Vec3::new(8.0, 1.5, 0.5);
        let (origin, direction) = ray(eye, IVec3::new(1, 5, -4));
        drawing.aim(origin, direction);
        let area = drawing.area();
        assert_eq!(area.min.x, 1);
        assert_eq!(area.max.x, 1, "one block thick");
        assert_eq!(
            area,
            EditBox::new(IVec3::new(1, 0, -4), IVec3::new(1, 5, 0))
        );
    }

    #[test]
    fn a_ray_along_the_plane_or_away_from_it_keeps_the_corner() {
        let mut drawing = Drawing::start(Tool::Build, IVec3::ZERO, IVec3::Y);
        drawing.aim(Vec3::new(0.5, 3.0, 0.5), Vec3::X);
        drawing.aim(Vec3::new(0.5, 3.0, 0.5), Vec3::Y);
        assert_eq!(drawing.area(), EditBox::new(IVec3::Y, IVec3::Y));
    }

    #[test]
    fn the_aim_finds_the_side_of_a_box_it_enters_or_from_inside_the_one_it_leaves() {
        let area = EditBox::new(IVec3::ZERO, IVec3::new(3, 3, 3));
        let (_, side) = aimed_side(&area, Vec3::new(2.0, 10.0, 2.0), Vec3::NEG_Y, 64.0).unwrap();
        assert_eq!(side, IVec3::Y);
        let (_, side) = aimed_side(&area, Vec3::new(-5.0, 2.0, 2.0), Vec3::X, 64.0).unwrap();
        assert_eq!(side, IVec3::NEG_X);
        let (_, side) = aimed_side(&area, Vec3::new(2.0, 2.0, 2.0), Vec3::Z, 64.0).unwrap();
        assert_eq!(side, IVec3::Z, "from inside, the side faced");
        assert!(aimed_side(&area, Vec3::new(-5.0, 2.0, 2.0), Vec3::NEG_X, 64.0).is_none());
        assert!(aimed_side(&area, Vec3::new(-100.0, 2.0, 2.0), Vec3::X, 64.0).is_none());
    }

    #[test]
    fn a_paste_stands_on_the_cell_aimed_at_with_its_middle_and_turns_with_its_size() {
        let size = IVec3::new(5, 2, 3);
        for turns in 0..4 {
            let area = paste_area(IVec3::new(10, 4, 10), size, turns);
            assert_eq!(area.size(), turned_size(size, turns));
            assert_eq!(area.min.y, 4);
            assert!(area.contains(IVec3::new(10, 4, 10)));
        }
        assert_eq!(turned_size(size, 1), IVec3::new(3, 2, 5));
    }

    #[test]
    fn a_stack_goes_where_the_player_looks_the_most_and_touches_its_box() {
        assert_eq!(dominant_step(Vec3::new(0.2, -0.9, 0.3)), IVec3::NEG_Y);
        assert_eq!(dominant_step(Vec3::new(-0.8, 0.1, 0.3)), IVec3::NEG_X);
        let area = EditBox::new(IVec3::ZERO, IVec3::new(1, 4, 2));
        let copies: Vec<EditBox> = stack_copies(&area, IVec3::Z, 2).collect();
        assert_eq!(copies.len(), 2);
        assert_eq!(
            copies[0].min.z,
            area.max.z + 1,
            "the first copy touches the box"
        );
        assert_eq!(copies[1].min.z, copies[0].max.z + 1);
    }
}
