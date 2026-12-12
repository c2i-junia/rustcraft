//! The shapes of a `build` of the agent bridge (`docs/rfcs/agent-bridge.md`): boxes, cylinders,
//! spheres, domes, cones, pyramids, lines and gable roofs, drawn one after the other in the edit
//! of the build, so that a house is a dozen of them and not thousands of cells.

use bevy::math::{IVec3, Vec2, Vec3, Vec3Swizzles};
use serde::Deserialize;
use shared::world::world_edit::{fills, EditBox, Fill, Material};
use shared::world::{BlockData, BlockId, ChunkMap};

use crate::network::names;
use crate::world_edit::CellEdit;

/// The most cells the boxes of the shapes of a build hold, their repeats counted: the server
/// looks at each of them in a tick.
pub const MAX_SHAPE_CELLS: u64 = 1 << 19;
/// The most times a shape is drawn.
const MAX_REPEATS: i32 = 256;

/// What is drawn in the box of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Box,
    /// Along its `axis`, upright by default.
    Cylinder,
    Sphere,
    /// The upper half of a sphere.
    Dome,
    Cone,
    Pyramid,
    /// From one corner to the other, a cell thick.
    Line,
    /// A gable roof: its two slopes climb from the long sides of the box to the ridge along its
    /// `axis`, the longest side by default, from the lowest y of the box.
    Roof,
}

/// An axis of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

/// Which cells of a shape are laid, as `/fill` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filling {
    #[default]
    Solid,
    Hollow,
    Walls,
    Outline,
}

impl From<Filling> for Fill {
    fn from(filling: Filling) -> Self {
        match filling {
            Filling::Solid => Fill::Solid,
            Filling::Hollow => Fill::Hollow,
            Filling::Walls => Fill::Walls,
            Filling::Outline => Fill::Outline,
        }
    }
}

/// A shape of a build.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeOrder {
    pub shape: Form,
    pub from: [i32; 3],
    pub to: [i32; 3],
    /// What it is made of, as `/fill` takes it: a block, a mix, or air. The stairs of a roof and
    /// of a pyramid are turned down its slopes.
    pub block: String,
    #[serde(default)]
    pub fill: Filling,
    #[serde(default)]
    pub axis: Option<Axis>,
    /// For a roof: what closes the two ends under its slopes, open without it.
    #[serde(default)]
    pub gable: Option<String>,
    /// For a roof: what its ridge is made of, where its width leaves a row between the slopes.
    #[serde(default)]
    pub ridge: Option<String>,
    /// The only block it lays over, `air` for the empty cells: any by default.
    #[serde(default)]
    pub only: Option<String>,
    /// `dx, dy, dz, times`: it is drawn `times` times in all, each a step further.
    #[serde(default)]
    pub repeat: Option<[i32; 4]>,
}

/// Where the cell `at` lies in `area`, from its centre, in halves of its size: within 1 on each
/// axis.
fn from_centre(area: &EditBox, at: IVec3) -> Vec3 {
    let centre = (area.min.as_vec3() + area.max.as_vec3() + 1.0) / 2.0;
    (at.as_vec3() + 0.5 - centre) / (area.size().as_vec3() / 2.0)
}

/// Whether `form` drawn in `area` holds the cell `at`. Under the box, a dome, a cone and a
/// pyramid go on as at their foot: their skin has no floor.
fn holds(form: Form, axis: Axis, area: &EditBox, at: IVec3) -> bool {
    let size = area.size();
    match form {
        Form::Box | Form::Line | Form::Roof => area.contains(at),
        Form::Cylinder => {
            let from = from_centre(area, at);
            let across = match axis {
                Axis::X => from.yz(),
                Axis::Y => from.xz(),
                Axis::Z => from.xy(),
            };
            area.contains(at) && across.length_squared() <= 1.0
        }
        Form::Sphere => from_centre(area, at).length_squared() <= 1.0,
        Form::Dome | Form::Cone | Form::Pyramid => {
            let at = at.with_y(at.y.max(area.min.y));
            if !area.contains(at) {
                return false;
            }
            let rise = at.y - area.min.y;
            match form {
                Form::Dome => {
                    let height = (rise as f32 + 0.5) / size.y as f32;
                    from_centre(area, at).with_y(height).length_squared() <= 1.0
                }
                Form::Cone => {
                    let half = Vec2::new(size.x as f32, size.z as f32) / 2.0;
                    // a tip of a cell, or of four when its sides are even
                    let radius =
                        (half * (1.0 - rise as f32 / size.y as f32)).max(Vec2::splat(0.71));
                    let aside = from_centre(area, at).xz() * half;
                    (aside / radius).length_squared() <= 1.0
                }
                _ => {
                    let half = (size.x.min(size.z) + 1) / 2;
                    let inset = rise * half / size.y;
                    let (low, high) = (at - area.min, area.max - at);
                    low.x.min(low.z).min(high.x).min(high.z) >= inset
                }
            }
        }
    }
}

/// The cells of the line from `a` to `b`, both included.
fn line(a: IVec3, b: IVec3) -> impl Iterator<Item = IVec3> {
    let steps = (b - a).abs().max_element();
    (0..=steps).map(move |step| {
        let along = step as f32 / steps.max(1) as f32;
        a + ((b - a).as_vec3() * along).round().as_ivec3()
    })
}

/// `block` turned down the slope that goes down toward `down`, if it is a stair: placed from
/// that side (`placed_from`), its low step down the slope and its high side up.
fn on_slope(block: BlockData, down: IVec3) -> BlockData {
    match shared::players::blocks::placed_from(block.id, down) {
        Some(placed) if block.id.is_stairs() => placed,
        _ => block,
    }
}

/// What a shape draws with: where it lays blocks, over which ones only.
struct Pen<'a> {
    edit: &'a mut CellEdit,
    chunks: &'a ChunkMap,
    only: Option<Option<BlockId>>,
}

impl Pen<'_> {
    fn lay(&mut self, at: IVec3, block: Option<BlockData>) {
        if let Some(only) = self.only {
            // what the shapes before it laid counts as laid
            let there = match self.edit.at(at) {
                Some(laid) => laid,
                None => self.chunks.get_block(at).copied(),
            };
            if there.map(|block| block.id) != only {
                return;
            }
        }
        self.edit.put(at, block);
    }
}

/// How many cells the server looks at to draw `order`.
fn cost(order: &ShapeOrder) -> u64 {
    let area = EditBox::new(order.from.into(), order.to.into());
    let times = order.repeat.map_or(1, |repeat| repeat[3].max(1));
    let cells = match order.shape {
        Form::Line => area.size().max_element() as u64,
        // its height is that of its slopes
        Form::Roof => {
            let size = area.size();
            let flat = size.x as u64 * size.z as u64;
            flat.saturating_mul(size.x.min(size.z) as u64)
        }
        _ => area.volume(),
    };
    cells.saturating_mul(times as u64)
}

/// Draws `shapes` in `edit`, one over the other, in the world `chunks`; or tells what is wrong
/// with one of them.
pub fn draw(edit: &mut CellEdit, chunks: &ChunkMap, shapes: &[ShapeOrder]) -> Result<(), String> {
    let cells = shapes
        .iter()
        .fold(0, |sum: u64, shape| sum.saturating_add(cost(shape)));
    if cells > MAX_SHAPE_CELLS {
        return Err(format!(
            "the shapes span {cells} cells: {MAX_SHAPE_CELLS} at most in a build"
        ));
    }
    for (index, order) in shapes.iter().enumerate() {
        draw_one(edit, chunks, order).map_err(|why| format!("shape {}: {why}", index + 1))?;
    }
    Ok(())
}

fn draw_one(edit: &mut CellEdit, chunks: &ChunkMap, order: &ShapeOrder) -> Result<(), String> {
    let material = names::agent_material(&order.block)?;
    let gable = order
        .gable
        .as_deref()
        .map(names::agent_material)
        .transpose()?;
    let ridge = order
        .ridge
        .as_deref()
        .map(names::agent_material)
        .transpose()?;
    if (gable.is_some() || ridge.is_some()) && order.shape != Form::Roof {
        return Err("only a roof has a gable and a ridge".into());
    }
    let only = match order.only.as_deref() {
        None => None,
        Some("air") => Some(None),
        Some(name) => Some(Some(names::block(name)?)),
    };
    let [dx, dy, dz, times] = order.repeat.unwrap_or([0, 0, 0, 1]);
    if !(1..=MAX_REPEATS).contains(&times) {
        return Err(format!("a shape is drawn 1 to {MAX_REPEATS} times"));
    }
    let mut pen = Pen { edit, chunks, only };
    for time in 0..times {
        let step = IVec3::new(dx, dy, dz) * time;
        let (from, to) = (IVec3::from(order.from) + step, IVec3::from(order.to) + step);
        let area = EditBox::new(from, to);
        match order.shape {
            Form::Line => line(from, to).for_each(|at| pen.lay(at, material.at(at))),
            Form::Roof => {
                let along = match order.axis {
                    Some(Axis::Y) => return Err("the ridge of a roof runs along x or z".into()),
                    Some(axis) => axis,
                    None if area.size().x >= area.size().z => Axis::X,
                    None => Axis::Z,
                };
                roof(
                    &mut pen,
                    &area,
                    along,
                    &material,
                    (gable.as_ref(), ridge.as_ref()),
                );
            }
            form => solid(&mut pen, &area, form, order, &material),
        }
    }
    Ok(())
}

/// Draws a shape of `form` that fills its box `area`.
fn solid(pen: &mut Pen, area: &EditBox, form: Form, order: &ShapeOrder, material: &Material) {
    let axis = order.axis.unwrap_or(Axis::Y);
    let (min, max) = (area.min, area.max);
    for y in min.y..=max.y {
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                let at = IVec3::new(x, y, z);
                if !fills(order.fill.into(), |at| holds(form, axis, area, at), at) {
                    continue;
                }
                let block = material.at(at).map(|block| match form {
                    Form::Pyramid => on_slope(block, outward(area, at)),
                    _ => block,
                });
                pen.lay(at, block);
            }
        }
    }
}

/// The side of `area` the cell `at` is the nearest to, as a step out of it.
fn outward(area: &EditBox, at: IVec3) -> IVec3 {
    let (low, high) = (at - area.min, area.max - at);
    [
        (low.x, IVec3::NEG_X),
        (high.x, IVec3::X),
        (low.z, IVec3::NEG_Z),
        (high.z, IVec3::Z),
    ]
    .into_iter()
    .min_by_key(|(distance, _)| *distance)
    .map_or(IVec3::ZERO, |(_, step)| step)
}

/// Draws a gable roof over `area`, its ridge along `along`.
fn roof(
    pen: &mut Pen,
    area: &EditBox,
    along: Axis,
    slope: &Material,
    (gable, ridge): (Option<&Material>, Option<&Material>),
) {
    // the steps along the ridge and across it, and the size of the roof on each
    let (run, across) = match along {
        Axis::X => (IVec3::X, IVec3::Z),
        _ => (IVec3::Z, IVec3::X),
    };
    let size = area.size();
    let (length, width) = (size.dot(run), size.dot(across));
    for row in 0..width {
        let (near, far) = (row, width - 1 - row);
        let rise = near.min(far);
        for step in 0..length {
            let foot = area.min + run * step + across * row;
            let at = foot + IVec3::Y * rise;
            let block = match near.cmp(&far) {
                std::cmp::Ordering::Less => slope.at(at).map(|block| on_slope(block, -across)),
                std::cmp::Ordering::Greater => slope.at(at).map(|block| on_slope(block, across)),
                std::cmp::Ordering::Equal => ridge.unwrap_or(slope).at(at),
            };
            pen.lay(at, block);
            let Some(gable) = gable.filter(|_| step == 0 || step == length - 1) else {
                continue;
            };
            for under in 0..rise {
                let at = foot + IVec3::Y * under;
                pen.lay(at, gable.at(at));
            }
        }
    }
}

#[cfg(test)]
mod tests;
