//! The tsunami as a client draws it: its own run of the shared water simulation, started from
//! the ground the server sends once (`TsunamiBed`) and pulled toward the depths it sends twice a
//! second (`TsunamiKeyframe`), so that the wave moves smoothly at the frame rate and never
//! drifts far from the server's. Its current is published where the movement prediction and the
//! floating blocks read it, and its surface is drawn as one sheet of water over the domain:
//! hidden where it is dry, and where it lies on the calm voxel sea that is drawn already.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::world::disasters::net::{unpack_bed, unpack_depths};
use shared::world::disasters::tsunami::{
    forcing, index, CurrentField, Domain, ShallowWater, CELL, DRY, GRID,
};
use shared::world::disasters::{DisasterId, Phase, STEP};

use super::ClientDisasters;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// The most steps of the water in a frame: a slow frame does not stall on catching up.
const MOST_STEPS: usize = 4;
/// How far a keyframe pulls the water toward the server's, at once.
const KEYFRAME_PULL: f32 = 0.5;
/// How far behind or ahead of a keyframe the water may be, in seconds, before it is set to it
/// outright: a player who comes within reach mid-wave.
const RESYNC_SECONDS: f32 = 1.5;
/// How far above the calm sea the water must stand to be drawn over the voxel sea, in blocks.
const OVER_THE_SEA: f32 = 0.3;
/// The colour of the water, and of its foam.
const WATER: [f32; 3] = [0.012, 0.06, 0.14];
const FOAM: [f32; 3] = [0.82, 0.88, 0.9];
/// How opaque the sheet is.
const OPACITY: f32 = 0.9;
/// Over how many cells the sheet fades out toward the border of its domain, beyond which the
/// sea is the voxel sea's: no wall of water stands at its edge.
const BORDER: f32 = 12.0;

/// The messages of the tsunamis read this frame, for `run_tsunamis`.
#[derive(Resource, Default)]
pub struct TsunamiInbox {
    pub beds: Vec<(DisasterId, i16, Vec<u8>)>,
    pub keyframes: Vec<(DisasterId, u64, Vec<u8>)>,
}

/// A tsunami the client runs.
pub(super) struct Run {
    water: ShallowWater,
    /// The seconds since it began that the water was stepped to.
    stepped: f32,
    /// The cells of the sea laid bare since it began: the server drained their voxel water, so
    /// the wave is drawn on them.
    bare: Vec<bool>,
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    entity: Entity,
}

#[derive(Resource, Default)]
pub(super) struct Runs(HashMap<DisasterId, Run>);

pub fn tsunami_plugin(app: &mut App) {
    app.init_resource::<TsunamiInbox>()
        .init_resource::<Runs>()
        .add_systems(OnExit(GameState::Game), forget_runs);
}

fn forget_runs(mut runs: ResMut<Runs>, mut inbox: ResMut<TsunamiInbox>) {
    runs.0.clear();
    *inbox = TsunamiInbox::default();
}

/// Starts, steps and draws the tsunamis the client knows of, and ends those it no longer does.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_tsunamis(
    mut runs: ResMut<Runs>,
    mut inbox: ResMut<TsunamiInbox>,
    mut disasters: ResMut<ClientDisasters>,
    mut world_map: ResMut<ClientWorldMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    shared::perf_scope!("client.disasters.tsunami");
    let inbox = &mut *inbox;
    for (id, sea_level, packed) in inbox.beds.drain(..) {
        let Some(bed) = unpack_bed(&packed) else {
            continue;
        };
        if let Some(run) = runs.0.get_mut(&id) {
            // the wave broke into something: its ground is lower
            run.water.bed = bed;
            continue;
        }
        let Some(spec) = disasters
            .shown
            .iter()
            .find(|shown| shown.spec().id == id)
            .map(|shown| *shown.spec())
        else {
            continue;
        };
        let domain = Domain::of(&spec);
        let water = ShallowWater::new(domain, bed, f32::from(sea_level));
        let mesh = meshes.add(sheet_mesh());
        let material = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.1,
            reflectance: 0.5,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        let entity = commands
            .spawn((
                Name::new("Tsunami"),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_xyz(domain.corner.x as f32, 0.0, domain.corner.y as f32),
                NoFrustumCulling,
                NotShadowCaster,
                NotShadowReceiver,
                DespawnOnExit(GameState::Game),
            ))
            .id();
        runs.0.insert(
            id,
            Run {
                water,
                stepped: 0.0,
                bare: vec![false; GRID * GRID],
                mesh,
                material,
                entity,
            },
        );
    }
    for (id, tick, packed) in inbox.keyframes.drain(..) {
        let (Some(run), Some(depth)) = (runs.0.get_mut(&id), unpack_depths(&packed)) else {
            continue;
        };
        let Some(spec) = disasters.shown.iter().find(|shown| shown.spec().id == id) else {
            continue;
        };
        let seconds = spec.spec().seconds_at(tick as f64);
        if (seconds - run.stepped).abs() > RESYNC_SECONDS {
            run.water.depth = depth;
            run.stepped = seconds;
        } else {
            run.water.blend_toward(&depth, KEYFRAME_PULL);
        }
    }

    // the runs of the tsunamis no longer shown end
    runs.0.retain(|id, run| {
        let shown = disasters.shown.iter().any(|shown| shown.spec().id == *id);
        if !shown {
            commands.entity(run.entity).try_despawn();
        }
        shown
    });

    let tick = disasters.tick;
    for shown in &mut disasters.shown {
        let id = shown.spec().id;
        let Some(run) = runs.0.get_mut(&id) else {
            continue;
        };
        let spec = *shown.spec();
        let Some(seconds) = tick.map(|tick| spec.seconds_at(tick)) else {
            continue;
        };
        let mut steps = 0;
        while run.stepped + STEP <= seconds && steps < MOST_STEPS {
            let at = run.stepped;
            run.water.step(STEP, |delay| forcing(&spec, at - delay));
            run.stepped += STEP;
            steps += 1;
        }
        for (cell, bare) in run.bare.iter_mut().enumerate() {
            *bare |= run.water.exposed(cell);
        }
        let current = Arc::new(run.water.current());
        let settled = matches!(spec.phase_at(seconds), Some((Phase::Scar, _)) | None);
        if let Some(mut mesh) = meshes.get_mut(&run.mesh) {
            shape_sheet(&mut mesh, &run.water, &current, &run.bare, settled);
        }
        shown.disaster.water = Some(current.clone());
        if let Some(active) = world_map.blocks.disasters.get_mut(id) {
            active.water = Some(current);
        }
        if let Some(mut material) = materials.get_mut(&run.material) {
            material.base_color = Color::linear_rgba(1.0, 1.0, 1.0, shown.presence);
        }
    }
}

/// A flat grid of `GRID` × `GRID` vertices, one at the centre of each cell of a domain, in the
/// domain's frame: `shape_sheet` moves them to the water.
fn sheet_mesh() -> Mesh {
    let cell = CELL as f32;
    let positions: Vec<[f32; 3]> = (0..GRID * GRID)
        .map(|k| {
            let (i, j) = (k % GRID, k / GRID);
            [(i as f32 + 0.5) * cell, 0.0, (j as f32 + 0.5) * cell]
        })
        .collect();
    let mut indices = Vec::with_capacity((GRID - 1) * (GRID - 1) * 6);
    for j in 0..GRID - 1 {
        for i in 0..GRID - 1 {
            let a = index(i, j) as u32;
            let b = index(i + 1, j) as u32;
            let c = index(i, j + 1) as u32;
            let d = index(i + 1, j + 1) as u32;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; GRID * GRID])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; GRID * GRID])
    .with_inserted_indices(Indices::U32(indices))
}

/// Whether the water of a cell is drawn, and how: its height, and how opaque it is (0 where the
/// ground or the voxel sea shows instead).
fn cell_look(water: &ShallowWater, cell: usize, bare: bool, settled: bool) -> (f32, f32) {
    let depth = water.depth[cell];
    let bed = water.bed[cell];
    if depth < DRY {
        // under the ground at its edge, so that the sheet meets the land
        return (bed - 0.3, 0.0);
    }
    let surface = bed + depth;
    let calm = water.sea_level - 0.4;
    if water.sea[cell] && (settled || !bare) && surface < water.sea_level + OVER_THE_SEA {
        // the calm sea, which the voxel water draws: the sheet stays under it
        return (surface.min(calm), 0.0);
    }
    let fade = border_fade(cell);
    let height = if water.sea[cell] {
        calm + (surface - calm) * fade
    } else {
        surface
    };
    (height, OPACITY * (depth / 0.4).min(1.0) * fade)
}

/// From 0 on the border of the domain to 1 `BORDER` cells inside it.
fn border_fade(cell: usize) -> f32 {
    let (i, j) = (cell % GRID, cell / GRID);
    let nearest = i.min(j).min(GRID - 1 - i).min(GRID - 1 - j);
    (nearest as f32 / BORDER).min(1.0)
}

/// Moves the vertices of the sheet to the surface of `water`, and colours it: deep water, foam
/// where it runs fast or breaks.
fn shape_sheet(
    mesh: &mut Mesh,
    water: &ShallowWater,
    current: &CurrentField,
    bare: &[bool],
    settled: bool,
) {
    let cell = CELL as f32;
    let looks: Vec<(f32, f32)> = (0..GRID * GRID)
        .map(|k| cell_look(water, k, bare[k], settled))
        .collect();
    let height = |i: usize, j: usize| looks[index(i, j)].0;
    let mut positions = Vec::with_capacity(GRID * GRID);
    let mut normals = Vec::with_capacity(GRID * GRID);
    let mut colours = Vec::with_capacity(GRID * GRID);
    for j in 0..GRID {
        for i in 0..GRID {
            let (y, opacity) = looks[index(i, j)];
            positions.push([(i as f32 + 0.5) * cell, y, (j as f32 + 0.5) * cell]);
            let dx = height((i + 1).min(GRID - 1), j) - height(i.saturating_sub(1), j);
            let dz = height(i, (j + 1).min(GRID - 1)) - height(i, j.saturating_sub(1));
            let normal = Vec3::new(-dx / (2.0 * cell), 1.0, -dz / (2.0 * cell)).normalize();
            normals.push(normal.to_array());
            let speed = current.velocity[index(i, j)].length();
            let steep = 1.0 - normal.y;
            let foam = ((speed - 4.0) / 8.0).max(steep * 4.0).clamp(0.0, 1.0);
            let colour = Vec3::from(WATER).lerp(Vec3::from(FOAM), foam);
            colours.push([colour.x, colour.y, colour.z, opacity.max(foam * opacity)]);
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
}

/// How loud the water of a tsunami is at `ears`, from 0 to 1, and where it is loudest: the water
/// within `close` blocks of the ears is heard whole, fading out at `far`; fast deep water is
/// loud.
pub fn loudest_water(field: &CurrentField, ears: Vec3, close: f32, far: f32) -> (f32, Vec3) {
    let mut loudest = (0.0, ears);
    for j in 0..GRID {
        for i in 0..GRID {
            let cell = index(i, j);
            let depth = field.surface[cell] - field.bed[cell];
            if depth < 0.3 {
                continue;
            }
            let speed = field.velocity[cell].length();
            if speed < 1.0 {
                continue;
            }
            let centre = field.domain.centre_of(i, j);
            let at = Vec3::new(centre.x, field.surface[cell], centre.y);
            let distance = at.distance(ears);
            if distance > far {
                continue;
            }
            let energy = (speed / 12.0).min(1.0) * (depth / 4.0).min(1.0);
            let fade = 1.0 - ((distance - close) / (far - close)).clamp(0.0, 1.0);
            let loud = energy * fade;
            if loud > loudest.0 {
                loudest = (loud, at);
            }
        }
    }
    loudest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::test_spec;
    use shared::world::disasters::DisasterKind;

    /// The water of a sea at 62 over a flat bed at 50.
    fn sea() -> ShallowWater {
        let spec = test_spec(DisasterKind::Tsunami, 3);
        ShallowWater::new(Domain::of(&spec), vec![50.0; GRID * GRID], 62.0)
    }

    /// A cell in the middle of the domain, far from its border.
    const MIDDLE: usize = GRID * GRID / 2 + GRID / 2;

    #[test]
    fn the_calm_sea_is_left_to_the_voxel_water_and_a_crest_is_drawn_over_it() {
        let mut water = sea();
        let (_, calm) = cell_look(&water, MIDDLE, false, false);
        assert_eq!(calm, 0.0, "the sheet shows on the calm sea");
        water.depth[MIDDLE] += 3.0;
        let (height, crest) = cell_look(&water, MIDDLE, false, false);
        assert!(crest > 0.0 && height > water.sea_level);
        // settled: the voxel sea is back, the sheet goes
        water.depth[MIDDLE] = 12.0;
        let (_, settled) = cell_look(&water, MIDDLE, true, true);
        assert_eq!(settled, 0.0);
    }

    #[test]
    fn a_sea_laid_bare_shows_the_water_coming_back_over_it() {
        let mut water = sea();
        water.depth[MIDDLE] = 2.0;
        let (_, hidden) = cell_look(&water, MIDDLE, false, false);
        let (_, drawn) = cell_look(&water, MIDDLE, true, false);
        assert_eq!(hidden, 0.0);
        assert!(drawn > 0.0);
        water.depth[MIDDLE] = 0.0;
        let (height, dry) = cell_look(&water, MIDDLE, true, false);
        assert_eq!(dry, 0.0);
        assert!(
            height < water.bed[MIDDLE],
            "a dry cell's vertex is under its ground"
        );
    }

    #[test]
    fn a_crest_fades_out_at_the_border_of_the_domain_instead_of_standing_as_a_wall() {
        let mut water = sea();
        let edge = index(0, GRID / 2);
        water.depth[edge] += 4.0;
        water.depth[MIDDLE] += 4.0;
        let (edge_height, edge_opacity) = cell_look(&water, edge, false, false);
        let (middle_height, middle_opacity) = cell_look(&water, MIDDLE, false, false);
        assert_eq!(edge_opacity, 0.0, "a wall of water stands at the border");
        assert!(edge_height < water.sea_level);
        assert!(middle_opacity > 0.0 && middle_height > water.sea_level);
    }
}
