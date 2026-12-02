//! The seas of clouds of the veils: a worldgen may lay a veil in its sky well (`SkyWell::veil`),
//! a band of clouds the client draws over the cells of the well whose surface is under its
//! bottom and over those within `SPREAD` cells of them, as one mesh per well built when the
//! wells change. A camera inside it sees a fog of
//! the colour of its clouds, white by day (`underwater_fog_system`, `white_out_color`).

use bevy::{
    light::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
};
use std::sync::Arc;

use shared::world::{splitmix64, SkyWell, Veil, SKY_WELL_STEP};
use shared::CHUNK_SIZE;

use super::field::{ALWAYS, NEVER};
use super::material::{CloudMaterial, CloudParams};
use super::mesh::{quads_mesh, Quad};
use super::{cloud_tint, overcast_cloud_color};
use crate::state::{GameSet, GameState};
use crate::world::celestial::sun_height;
use crate::world::overcast::Overcast;
use crate::world::shaders::cloud_brightness;
use crate::world::shaders::ShaderFeatures;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::{
    granted_render_distance, GraphicsSettings, MaterialResource, RenderDistance,
    ServerRenderDistanceLimit, WorldSkyWells,
};

/// The side of a cell of the sea, in blocks: a cell of a well holds 2 by 2 of them.
pub const SEA_CELL: i32 = 4;

/// How far the top of a cell of the sea rises over the veil's top or sinks under it, at most,
/// in blocks, by steps of `SWELL_STEP`.
pub const SWELL: i32 = 6;
const SWELL_STEP: i32 = 2;

/// How far the sea spreads from the cells of its well lowered under the veil's bottom, in cells
/// of the well (8 blocks): one sample per cell misses the air beside a wall or a spire that
/// rises out of the sea, and over the cells that are not lowered, the sea hides in their rock.
pub const SPREAD: i32 = 6;

/// The cells of the sea along a side of a swell of its tops.
const SWELL_WIDTH: i32 = 3;

/// The seed of the tops of the sea.
const SEED: u64 = 0x5EA0_F0C1_0D5E_A000;

/// How opaque the sea is.
const OPACITY: f32 = 0.96;

/// Where the sea starts to fade out, as a part of the edge of the render distance, where it is
/// gone.
const FADE_START: f32 = 0.9;

/// The colour of the fog inside a sea under the clear noon sky, `#e9eef2` in linear RGB, which
/// darkens and greys as its clouds do.
pub const WHITE_OUT: Vec3 = Vec3::new(0xe9 as f32 / 255., 0xee as f32 / 255., 0xf2 as f32 / 255.);

/// A sea of clouds, one per well with a veil, drawn in colour, with a child that draws its depth
/// first (see `CloudMaterial`).
#[derive(Component)]
pub struct VeilSea;

/// The entities that draw a sea, its colour and its depth, whose uniforms the clouds of the sky
/// leave alone.
#[derive(Component)]
pub(crate) struct VeilDrawing;

/// The seas of the veils, drawn while in game.
pub fn veil_sea_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (veil_sea_system, veil_uniforms_system)
            .chain()
            .after(GameSet::Camera)
            .run_if(in_state(GameState::Game)),
    );
}

/// The cell of the sea that holds the column `(x, z)`.
fn sea_cell(x: f32, z: f32) -> IVec2 {
    IVec2::new(x.floor() as i32, z.floor() as i32).div_euclid(IVec2::splat(SEA_CELL))
}

/// The cell of `well` (from its first) that holds the cell `cell` of the sea.
fn well_cell(well: &SkyWell, cell: IVec2) -> IVec2 {
    (cell * SEA_CELL - well.min).div_euclid(IVec2::splat(SKY_WELL_STEP))
}

/// Whether the cell `cell` of `well` (from its first) is in the well and lowered under the
/// bottom of `veil`.
fn lowered(well: &SkyWell, veil: &Veil, cell: IVec2) -> bool {
    let at = well.min + cell * SKY_WELL_STEP;
    well.surface(at.x, at.y)
        .is_some_and(|surface| surface < i32::from(veil.bottom))
}

/// Whether the sea of `veil` covers the cell `cell` of `well` (from its first): a cell of the
/// well lowered under the veil's bottom, or within `SPREAD` cells of one.
fn covers_cell(well: &SkyWell, veil: &Veil, cell: IVec2) -> bool {
    if cell.cmplt(IVec2::ZERO).any() || cell.cmpge(well.size).any() {
        return false;
    }
    (-SPREAD..=SPREAD).any(|dx| {
        (-SPREAD..=SPREAD).any(|dz| {
            dx * dx + dz * dz <= SPREAD * SPREAD && lowered(well, veil, cell + IVec2::new(dx, dz))
        })
    })
}

/// Whether the sea of `veil` covers the cell `cell` of the sea (`covers_cell`).
fn covers(well: &SkyWell, veil: &Veil, cell: IVec2) -> bool {
    covers_cell(well, veil, well_cell(well, cell))
}

/// A number in `[0, 1)` for the point `at`, one series per `seed`.
fn unit(seed: u64, at: IVec2) -> f32 {
    let hash = splitmix64(splitmix64(seed ^ at.x as u32 as u64) ^ at.y as u32 as u64);
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

/// The height of the top of the cell `cell` of the sea of `veil`: the veil's top, risen or sunk
/// by up to `SWELL` blocks by steps of `SWELL_STEP`, along swells `SWELL_WIDTH` cells wide; at
/// least a block over the bottom.
fn top_of(veil: &Veil, cell: IVec2) -> i32 {
    let base = cell.div_euclid(IVec2::splat(SWELL_WIDTH));
    let f = (cell - base * SWELL_WIDTH).as_vec2() / SWELL_WIDTH as f32;
    let corner = |dx: i32, dz: i32| unit(SEED, base + IVec2::new(dx, dz));
    let row = |dz: i32| corner(0, dz).lerp(corner(1, dz), f.x);
    // the swells, roughened cell by cell
    let swell = 0.75 * row(0).lerp(row(1), f.y) + 0.25 * unit(!SEED, cell);
    let steps = 2 * SWELL / SWELL_STEP + 1;
    let step = ((swell * steps as f32) as i32).min(steps - 1);
    (i32::from(veil.top) - SWELL + step * SWELL_STEP).max(i32::from(veil.bottom) + 1)
}

/// Where the sea of `veil` over `well` stands, in blocks of the world: the middle of the well,
/// halfway between the veil's bottom and its top. Its mesh is laid out around it.
pub fn sea_centre(well: &SkyWell, veil: &Veil) -> Vec3 {
    let middle = well.min.as_vec2() + well.size.as_vec2() * SKY_WELL_STEP as f32 / 2.;
    let height = (f32::from(veil.top) + f32::from(veil.bottom)) / 2.;
    Vec3::new(middle.x, height, middle.y)
}

/// The faces of the sea of `veil` over `well`, around `sea_centre`: the top of each cell it
/// covers (`covers_cell`), sides down to the top of a lower neighbour or to the bottom where the neighbour is
/// not covered, and an underside at the bottom.
fn sea_quads(well: &SkyWell, veil: &Veil) -> Vec<Quad> {
    let per_well_cell = SKY_WELL_STEP / SEA_CELL;
    let first = well.min.div_euclid(IVec2::splat(SEA_CELL));
    let bottom = i32::from(veil.bottom);
    let centre = sea_centre(well, veil);
    // `covers_cell` of each cell of the well, once
    let covered: Vec<bool> = (0..well.size.x)
        .flat_map(|cx| (0..well.size.y).map(move |cz| IVec2::new(cx, cz)))
        .map(|cell| covers_cell(well, veil, cell))
        .collect();
    let height = |cell: IVec2| {
        let at = well_cell(well, cell);
        let inside = at.cmpge(IVec2::ZERO).all() && at.cmplt(well.size).all();
        (inside && covered[(at.x * well.size.y + at.y) as usize]).then(|| top_of(veil, cell))
    };
    let face = |min: Vec3, max: Vec3, normal: IVec3| Quad {
        min: min - centre,
        max: max - centre,
        normal,
        high: ALWAYS,
        low: NEVER,
    };
    let mut quads = Vec::new();
    for i in 0..well.size.x * per_well_cell {
        for j in 0..well.size.y * per_well_cell {
            let cell = first + IVec2::new(i, j);
            let Some(top) = height(cell) else {
                continue;
            };
            let (x0, z0) = ((cell.x * SEA_CELL) as f32, (cell.y * SEA_CELL) as f32);
            let (x1, z1) = (x0 + SEA_CELL as f32, z0 + SEA_CELL as f32);
            let y = |height: i32| height as f32;
            quads.push(face(
                Vec3::new(x0, y(top), z0),
                Vec3::new(x1, y(top), z1),
                IVec3::Y,
            ));
            quads.push(face(
                Vec3::new(x0, y(bottom), z0),
                Vec3::new(x1, y(bottom), z1),
                IVec3::NEG_Y,
            ));
            for normal in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                let low = height(cell + normal.xz()).unwrap_or(bottom);
                if low >= top {
                    continue;
                }
                let (min, max) = match normal {
                    IVec3::X => (Vec3::new(x1, y(low), z0), Vec3::new(x1, y(top), z1)),
                    IVec3::NEG_X => (Vec3::new(x0, y(low), z0), Vec3::new(x0, y(top), z1)),
                    IVec3::Z => (Vec3::new(x0, y(low), z1), Vec3::new(x1, y(top), z1)),
                    _ => (Vec3::new(x0, y(low), z0), Vec3::new(x1, y(top), z0)),
                };
                quads.push(face(min, max, normal));
            }
        }
    }
    quads
}

/// The mesh of the sea of `veil` over `well`, in blocks from `sea_centre`, for `CloudMaterial`.
pub fn veil_sea_mesh(well: &SkyWell, veil: &Veil) -> Mesh {
    quads_mesh(&sea_quads(well, veil))
}

/// Whether `at` is inside the sea of a veil of `wells`: over a cell it covers (`covers_cell`, as
/// its mesh), between the veil's bottom and the top of that cell.
pub fn in_veil(wells: &WorldSkyWells, at: Vec3) -> bool {
    let cell = sea_cell(at.x, at.z);
    wells.0.iter().any(|well| {
        well.veil.as_ref().is_some_and(|veil| {
            covers(well, veil, cell)
                && at.y >= f32::from(veil.bottom)
                && at.y <= top_of(veil, cell) as f32
        })
    })
}

/// The meshes of the seas of a world, with its wells and the centre of each sea.
struct SeaMeshes {
    wells: Arc<[SkyWell]>,
    seas: Vec<(Handle<Mesh>, Vec3)>,
}

/// The worlds whose seas are kept built: building them takes 5-9 ms of the frame a world
/// shows, which entering one of the last worlds again, as a transfer back to a lobby, need not
/// pay.
const SEAS_KEPT: usize = 4;

/// Draws a sea for each well of the world with a veil, built again when the wells change, and
/// none where the world has no veil.
fn veil_sea_system(
    wells: Option<Res<WorldSkyWells>>,
    seas: Query<Entity, With<VeilSea>>,
    resources: Option<Res<MaterialResource>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CloudMaterial>>,
    mut built: Local<Vec<SeaMeshes>>,
    mut commands: Commands,
) {
    if wells.as_ref().is_some_and(|wells| !wells.is_changed()) {
        return;
    }
    shared::perf_scope!("client.clouds.veil_sea");
    for sea in &seas {
        commands.entity(sea).despawn();
    }
    let Some(wells) = wells else {
        return;
    };
    let kept = built.iter().position(|world| {
        *world.wells == *wells.0 && world.seas.iter().all(|(mesh, _)| meshes.contains(mesh))
    });
    let world = match kept {
        Some(index) => built.remove(index),
        None => SeaMeshes {
            wells: wells.0.clone(),
            seas: wells
                .0
                .iter()
                .filter_map(|well| {
                    let veil = well.veil.as_ref()?;
                    let mesh = veil_sea_mesh(well, veil);
                    (mesh.count_vertices() > 0).then(|| (meshes.add(mesh), sea_centre(well, veil)))
                })
                .collect(),
        },
    };
    // the last world entered last, the oldest forgotten
    built.push(world);
    if built.len() > SEAS_KEPT {
        built.remove(0);
    }
    let built = built.last().expect("just pushed");
    let weather = resources.map(|resources| resources.weather.clone());
    let weather = weather.unwrap_or_default();
    for (mesh, centre) in &built.seas {
        commands
            .spawn((
                Name::new("Veil sea"),
                VeilSea,
                VeilDrawing,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials.add(CloudMaterial {
                    weather: weather.clone(),
                    ..default()
                })),
                Transform::from_translation(*centre),
                Visibility::default(),
                NotShadowCaster,
                NotShadowReceiver,
                DespawnOnExit(GameState::Game),
            ))
            .with_child((
                Name::new("Veil sea depth"),
                VeilDrawing,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials.add(CloudMaterial {
                    depth_only: true,
                    weather: weather.clone(),
                    ..default()
                })),
                NotShadowCaster,
                NotShadowReceiver,
            ));
    }
}

/// The colours of the seas at the world clock `tick` under `overcast`, in linear RGB: the tint
/// of their tops, that of the sky clouds brightened as theirs is (`cloud_brightness`), and the
/// grey of the overcast, which takes over from it with the overcast level.
fn sea_colors(tick: u64, overcast: Overcast, graphics: Option<&GraphicsSettings>) -> (Vec3, Vec3) {
    let physical_sky = graphics.is_some_and(|graphics| ShaderFeatures::of(graphics.shaders).sky);
    let tint = cloud_tint(tick).to_linear().to_vec3() * cloud_brightness(graphics);
    let grey = overcast_cloud_color(overcast, sun_height(tick), physical_sky);
    (tint, grey)
}

/// The colour of the fog inside a sea at the world clock `tick` under `overcast`: `WHITE_OUT`
/// lit as the tops of the sea are, so that it is near white under the noon sky and as dark as
/// the sea at night.
pub fn white_out_color(
    tick: u64,
    overcast: Overcast,
    graphics: Option<&GraphicsSettings>,
) -> Color {
    let (tint, grey) = sea_colors(tick, overcast, graphics);
    let color = WHITE_OUT * tint.lerp(grey, overcast.level);
    Color::linear_rgb(color.x, color.y, color.z)
}

/// Gives the materials of the seas the tint of the clouds at the hour and in the weather,
/// brightened here as `brighten_clouds` brightens the sky clouds' (which leaves the seas
/// alone), nearly opaque, faded out at the edge of the render distance. A material is written
/// only when its uniforms change.
pub(crate) fn veil_uniforms_system(
    time: Res<ClientTime>,
    weather: Option<Res<ClientWeather>>,
    graphics: Option<Res<GraphicsSettings>>,
    render_distance: Option<Res<RenderDistance>>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    drawings: Query<&MeshMaterial3d<CloudMaterial>, With<VeilDrawing>>,
    mut materials: ResMut<Assets<CloudMaterial>>,
) {
    let overcast = Overcast::current(weather.as_deref());
    let (tint, grey) = sea_colors(time.0, overcast, graphics.as_deref());
    let distance = granted_render_distance(render_distance.as_deref(), server_limit.as_deref());
    let edge = (distance * CHUNK_SIZE as u32) as f32;
    let params = CloudParams {
        tint: tint.extend(1.),
        opacity: OPACITY,
        fade_start: FADE_START * edge,
        fade_end: edge,
        // every face of the sea shows
        threshold: 0.,
        overcast: grey.extend(overcast.level),
    };
    for material in &drawings {
        // Only a changed material is sent to the GPU again
        if materials.get(material).is_some_and(|m| m.params != params) {
            if let Some(mut material) = materials.get_mut(material) {
                material.params = params;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use bevy::state::app::StatesPlugin;

    const VEIL: Veil = Veil {
        top: -40,
        bottom: -90,
        flock: 0,
    };

    /// A well of 4 by 4 cells from `(-16, 8)`, the cells `(1, 2)` and `(3, 0)` lowered to -200
    /// and `(0, 0)` to -60 (over the bottom), with `veil`.
    fn well(veil: Option<Veil>) -> SkyWell {
        let mut surfaces = vec![SkyWell::KEEP; 16];
        surfaces[4 + 2] = -200;
        surfaces[3 * 4] = -200;
        surfaces[0] = -60;
        SkyWell {
            min: IVec2::new(-16, 8),
            size: IVec2::splat(4),
            surfaces,
            veil,
        }
    }

    /// A well of 16 by 3 cells from `(-16, 8)`, the cell `(1, 1)` lowered to -200 and `(2, 1)`
    /// to -60 (over the bottom), with `VEIL`.
    fn long_well() -> SkyWell {
        let mut surfaces = vec![SkyWell::KEEP; 16 * 3];
        surfaces[3 + 1] = -200;
        surfaces[2 * 3 + 1] = -60;
        SkyWell {
            min: IVec2::new(-16, 8),
            size: IVec2::new(16, 3),
            surfaces,
            veil: Some(VEIL),
        }
    }

    /// The cells of `long_well` its sea covers: those within `SPREAD` (6) cells of `(1, 1)`,
    /// up to `(7, 1)` on its row and `(6, 0)` and `(6, 2)` on the others.
    fn long_well_covers(cell: IVec2) -> bool {
        (0..3).contains(&cell.y) && cell.x >= 0 && cell.x <= if cell.y == 1 { 7 } else { 6 }
    }

    #[test]
    fn veil_sea_mesh_covers_the_lowered_cells_and_those_within_its_spread() {
        let well = long_well();
        let mesh = veil_sea_mesh(&well, &VEIL);
        // in blocks of the world: the mesh is laid out around the centre of the sea
        let centre = sea_centre(&well, &VEIL);
        let positions: Vec<[f32; 3]> = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .iter()
            .map(|p| (Vec3::from(*p) + centre).to_array())
            .collect();
        assert!(!positions.is_empty());
        let (top, bottom) = (f32::from(VEIL.top), f32::from(VEIL.bottom));
        for p in &positions {
            assert!(
                p[1] == bottom || (top - 6.0..=top + 6.0).contains(&p[1]),
                "{p:?}"
            );
        }
        // Tops and undersides, flat at the bottom, over the covered cells and none other
        let horizontal: Vec<_> = positions
            .chunks(4)
            .filter(|quad| quad.iter().all(|p| p[1] == quad[0][1]))
            .collect();
        let (undersides, tops): (Vec<_>, Vec<_>) =
            horizontal.iter().partition(|quad| quad[0][1] == bottom);
        let cells = |quads: &[&&[[f32; 3]]]| {
            let mut cells = std::collections::BTreeMap::<[i32; 2], f32>::new();
            for quad in quads {
                let min = |i: usize| quad.iter().map(|p| p[i]).fold(f32::MAX, f32::min);
                let max = |i: usize| quad.iter().map(|p| p[i]).fold(f32::MIN, f32::max);
                let cell = (IVec2::new(min(0) as i32, min(2) as i32) - well.min)
                    .div_euclid(IVec2::splat(SKY_WELL_STEP));
                *cells.entry(cell.to_array()).or_default() += (max(0) - min(0)) * (max(2) - min(2));
            }
            cells
        };
        let expected: std::collections::BTreeMap<[i32; 2], f32> = (0..16)
            .flat_map(|cx| (0..3).map(move |cz| IVec2::new(cx, cz)))
            .filter(|cell| long_well_covers(*cell))
            .map(|cell| (cell.to_array(), 64.))
            .collect();
        assert_eq!(expected.len(), 8 + 7 + 7);
        assert_eq!(cells(&undersides), expected);
        assert_eq!(cells(&tops), expected);
        // the spread ends 6 cells from the lowered one: (7, 1) is covered, (8, 1) is not
        assert!(covers_cell(&well, &VEIL, IVec2::new(7, 1)));
        assert!(!covers_cell(&well, &VEIL, IVec2::new(8, 1)));
        // the tops step by 2 around the top
        assert!(tops.iter().all(|quad| (quad[0][1] - top) % 2. == 0.));
        let heights: std::collections::BTreeSet<i32> =
            tops.iter().map(|quad| quad[0][1] as i32).collect();
        assert!(heights.len() > 1, "{heights:?}");
    }

    /// The cell of the sea a side looks out of, in blocks of the world from `centre`.
    fn side_cell(quad: &Quad, centre: Vec3) -> IVec2 {
        let min = quad.min + centre;
        let cell = |v: f32| (v.round() as i32).div_euclid(SEA_CELL);
        let (x, z) = (cell(min.x), cell(min.z));
        match quad.normal {
            IVec3::X => IVec2::new(x - 1, z),
            IVec3::Z => IVec2::new(x, z - 1),
            _ => IVec2::new(x, z),
        }
    }

    /// Every covered cell has a side towards each neighbour lower than its top: down to the
    /// bottom towards a cell not covered (the well's edge included), down to the neighbour's
    /// top towards a covered one, and none towards a neighbour as high or higher.
    #[test]
    fn the_sides_close_the_sea_at_its_edges_and_step_down_to_a_lower_neighbour() {
        // the cells (1, 2) and (2, 2) lowered side by side, (3, 0) on the well's edge: the sea
        // spreads over the whole well, and its edges are the well's
        let mut well = well(Some(VEIL));
        well.surfaces[2 * 4 + 2] = -200;
        let centre = sea_centre(&well, &VEIL);
        let bottom = i32::from(VEIL.bottom);
        let covered = |cell: IVec2| covers(&well, &VEIL, cell);
        let mut found = std::collections::BTreeMap::new();
        for quad in sea_quads(&well, &VEIL) {
            if quad.normal.y != 0 {
                continue;
            }
            let cell = side_cell(&quad, centre);
            let heights = (
                (quad.min.y + centre.y) as i32,
                (quad.max.y + centre.y) as i32,
            );
            let normal = quad.normal.xz();
            assert!(
                found
                    .insert((cell.to_array(), normal.to_array()), heights)
                    .is_none(),
                "two sides of {cell} towards {normal}"
            );
        }
        let mut expected = std::collections::BTreeMap::new();
        let first = well.min / SEA_CELL;
        for i in 0..well.size.x * 2 {
            for j in 0..well.size.y * 2 {
                let cell = first + IVec2::new(i, j);
                if !covered(cell) {
                    continue;
                }
                let top = top_of(&VEIL, cell);
                for normal in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                    let next = cell + normal;
                    let low = if covered(next) {
                        top_of(&VEIL, next)
                    } else {
                        bottom
                    };
                    if low < top {
                        expected.insert((cell.to_array(), normal.to_array()), (low, top));
                    }
                }
            }
        }
        assert_eq!(found, expected);
        // the edges are closed from the bottom: around the well's 8 by 8 sea cells
        let closing = expected.values().filter(|(low, _)| *low == bottom).count();
        assert_eq!(closing, 2 * (8 + 8));
        // and inside, a side steps down to a lower neighbour's top
        assert!(expected.values().any(|(low, _)| *low > bottom));
    }

    #[test]
    fn in_veil_is_true_between_bottom_and_top_over_a_covered_cell() {
        let wells = WorldSkyWells(Arc::from(vec![long_well()]));
        // the middle of the lowered cell (1, 1)
        let (x, z) = (-16. + 12., 8. + 12.);
        let at = |y: f32| Vec3::new(x, y, z);
        assert!(in_veil(&wells, at(-90.)));
        assert!(in_veil(&wells, at(-65.)));
        assert!(in_veil(&wells, at(-46.)));
        assert!(!in_veil(&wells, at(-90.5)));
        assert!(!in_veil(&wells, at(-33.5)));
        // as its mesh: over a cell within the spread, lowered or not, and not over one 7 cells
        // away, nor out of the well
        for cx in 0..16 {
            for cz in 0..3 {
                let (x, z) = (-16. + 8. * cx as f32 + 4., 8. + 8. * cz as f32 + 4.);
                let covered = long_well_covers(IVec2::new(cx, cz));
                let y = top_of(&VEIL, sea_cell(x, z)) as f32 - 0.5;
                assert_eq!(in_veil(&wells, Vec3::new(x, y, z)), covered, "{cx} {cz}");
            }
        }
        assert!(!in_veil(&wells, Vec3::new(-20., -65., 20.)));
        // a well without a veil
        let mut bare = long_well();
        bare.veil = None;
        let bare = WorldSkyWells(Arc::from(vec![bare]));
        assert!(!in_veil(&bare, at(-65.)));
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<CloudMaterial>()
            .insert_state(GameState::Game)
            .insert_resource(ClientTime(0))
            .insert_resource(RenderDistance { distance: 8 })
            .add_systems(
                Update,
                (veil_sea_system, veil_uniforms_system)
                    .chain()
                    .run_if(in_state(GameState::Game)),
            );
        app
    }

    fn seas(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<Entity, With<VeilSea>>()
            .iter(app.world())
            .count()
    }

    /// With the physical sky, the sea is as bright as the sky clouds, brightened once, however
    /// its uniforms and `brighten_clouds` are ordered, and its material is left alone while
    /// nothing changes.
    #[test]
    fn the_sea_is_brightened_once_with_the_physical_sky_whatever_the_order() {
        use crate::world::shaders::{brighten_clouds, cloud_brightness};

        for brighten_first in [true, false] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
                .init_asset::<Mesh>()
                .init_asset::<CloudMaterial>()
                .insert_state(GameState::Game)
                .insert_resource(ClientTime(0))
                .insert_resource(RenderDistance { distance: 8 })
                .insert_resource(GraphicsSettings::default())
                .insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
            if brighten_first {
                app.add_systems(
                    Update,
                    (brighten_clouds, veil_sea_system, veil_uniforms_system).chain(),
                );
            } else {
                app.add_systems(
                    Update,
                    (veil_sea_system, veil_uniforms_system, brighten_clouds).chain(),
                );
            }
            let brightness = cloud_brightness(Some(&GraphicsSettings::default()));
            assert!(brightness > 1.);
            let expected = cloud_tint(0).to_linear().to_vec3() * brightness;
            for frame in 0..4 {
                app.update();
                let world = app.world_mut();
                let handles: Vec<_> = world
                    .query_filtered::<&MeshMaterial3d<CloudMaterial>, With<VeilDrawing>>()
                    .iter(world)
                    .map(|material| material.0.clone())
                    .collect();
                assert_eq!(handles.len(), 2);
                let materials = world.resource::<Assets<CloudMaterial>>();
                for handle in &handles {
                    let tint = materials.get(handle).unwrap().params.tint.truncate();
                    assert!(
                        tint.abs_diff_eq(expected, 1e-5),
                        "{brighten_first} {frame}: {tint}"
                    );
                }
                // written once, then left alone
                if frame > 1 {
                    let mut changed = world.resource_mut::<Messages<AssetEvent<CloudMaterial>>>();
                    let modified = changed
                        .drain()
                        .filter(|event| matches!(event, AssetEvent::Modified { .. }))
                        .count();
                    assert_eq!(modified, 0, "{brighten_first} {frame}");
                } else {
                    world
                        .resource_mut::<Messages<AssetEvent<CloudMaterial>>>()
                        .clear();
                }
            }
        }
    }

    #[test]
    fn the_same_wells_again_draw_their_sea_with_the_mesh_built_for_them() {
        let mut app = app();
        let mesh_of_the_sea = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<&Mesh3d, With<VeilSea>>()
                .single(world)
                .unwrap()
                .0
                .clone()
        };
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        let first = mesh_of_the_sea(&mut app);
        // another world, then the first one again, as its own new resource
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(None)])));
        app.update();
        assert_eq!(seas(&mut app), 0);
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        assert_eq!(mesh_of_the_sea(&mut app), first);
        assert_eq!(seas(&mut app), 1);
    }

    #[test]
    fn no_veil_draws_no_cloud_sea() {
        let mut app = app();
        app.update();
        assert_eq!(seas(&mut app), 0);
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(None)])));
        app.update();
        app.update();
        assert_eq!(seas(&mut app), 0);
    }

    #[test]
    fn a_veil_draws_a_sea_rebuilt_when_the_wells_change_and_gone_with_the_veil() {
        let mut app = app();
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        let sea = app
            .world_mut()
            .query_filtered::<Entity, With<VeilSea>>()
            .single(app.world())
            .unwrap();
        // kept while the wells stay, where the sea is
        app.update();
        assert!(app.world().get_entity(sea).is_ok());
        assert_eq!(
            app.world().get::<Transform>(sea).unwrap().translation,
            sea_centre(&well(Some(VEIL)), &VEIL)
        );
        // nearly opaque, faded out at the edge of the render distance
        let handle = app
            .world()
            .get::<MeshMaterial3d<CloudMaterial>>(sea)
            .unwrap()
            .0
            .clone();
        let params = app
            .world()
            .resource::<Assets<CloudMaterial>>()
            .get(&handle)
            .unwrap()
            .params;
        assert_eq!(params.opacity, 0.96);
        assert_eq!((params.fade_start, params.fade_end), (0.9 * 128., 128.));

        app.insert_resource(WorldSkyWells(Arc::from(vec![
            well(Some(VEIL)),
            well(Some(VEIL)),
        ])));
        app.update();
        assert!(app.world().get_entity(sea).is_err());
        assert_eq!(seas(&mut app), 2);

        app.insert_resource(WorldSkyWells(Arc::from(vec![well(None)])));
        app.update();
        assert_eq!(seas(&mut app), 0);
    }
}
