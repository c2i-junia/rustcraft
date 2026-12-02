use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::KeyMap;
use crate::world::materials::{ChunkMaterial, MaterialResource};
use crate::world::GlobalMaterial;
use bevy::asset::AssetEventSystems;
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::pbr::wireframe::{
    check_wireframe_entities_needing_specialization, Mesh3dWireframe, WireframeConfig,
    WireframeEntitiesNeedingSpecialization, WireframeLineWidth, WireframeTopology,
};
use bevy::prelude::*;

#[derive(Resource)]
pub struct BlockDebugWireframeSettings {
    pub is_enabled: bool,
}

pub fn toggle_wireframe_system(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<BlockDebugWireframeSettings>,
    mut config: ResMut<WireframeConfig>,
    material_resource: ResMut<MaterialResource>,
    mut materials: ResMut<Assets<ChunkMaterial>>,
    key_map: Res<KeyMap>,
) {
    if !is_action_just_pressed(
        GameAction::ToggleBlockWireframeDebugMode,
        &keyboard_input,
        &key_map,
    ) {
        return;
    }
    settings.is_enabled = !settings.is_enabled;
    config.global = settings.is_enabled;

    // The blocks turn translucent so that the wireframes behind them show through
    for (blocks, alpha_mode) in [
        (GlobalMaterial::Blocks, AlphaMode::AlphaToCoverage),
        (GlobalMaterial::OpaqueBlocks, AlphaMode::Opaque),
    ] {
        let blocks_material = material_resource
            .chunk_materials
            .get(&blocks)
            .and_then(|handle| materials.get_mut(handle));
        if let Some(mut material) = blocks_material {
            if settings.is_enabled {
                material.base.alpha_mode = AlphaMode::Blend;
                material.base.base_color.set_alpha(0.3);
            } else {
                material.base.alpha_mode = alpha_mode;
                material.base.base_color.set_alpha(1.0);
            }
        }
    }
}

/// Bevy's `check_wireframe_entities_needing_specialization` goes through every mesh entity in
/// each frame (`AssetChanged<Mesh3d>`): 1.6 ms of every frame with the chunks of a render
/// distance of 32, up to 84 ms in a frame that shows many meshes, for wireframes drawn only in
/// this debug mode. It runs only while they are drawn, and two frames after, to take their
/// removal (`check_drawn_wireframes`).
pub fn check_wireframes_only_when_drawn(app: &mut App) {
    app.remove_systems_in_set(
        PostUpdate,
        check_wireframe_entities_needing_specialization,
        ScheduleCleanupPolicy::RemoveSystemsOnly,
    )
    .expect("the WireframePlugin added first");
    app.add_systems(PostUpdate, check_drawn_wireframes.after(AssetEventSystems));
}

/// The meshes that changed are wireframes to draw again only while the wireframes are drawn:
/// once they are switched on, every mesh is given its wireframe (`Mesh3dWireframe`), a change
/// this sees. Off, nothing is kept, and the meshes removed meanwhile are not looked at.
#[allow(clippy::type_complexity)]
fn check_drawn_wireframes(
    config: Res<WireframeConfig>,
    mut drawn_for: Local<u8>,
    changed: Query<
        Entity,
        Or<(
            Changed<Mesh3d>,
            AssetChanged<Mesh3d>,
            Changed<Mesh3dWireframe>,
            AssetChanged<Mesh3dWireframe>,
            Changed<WireframeLineWidth>,
            Changed<WireframeTopology>,
        )>,
    >,
    mut needing: ResMut<WireframeEntitiesNeedingSpecialization>,
    mut removed_meshes: RemovedComponents<Mesh3d>,
    mut removed_wireframes: RemovedComponents<Mesh3dWireframe>,
) {
    // in the frame they are switched off and the next, their removal is taken
    *drawn_for = if config.global {
        3
    } else {
        drawn_for.saturating_sub(1)
    };
    if *drawn_for > 0 {
        check_wireframe_entities_needing_specialization(
            changed,
            needing,
            removed_meshes,
            removed_wireframes,
        );
        return;
    }
    if !needing.changed.is_empty() || !needing.removed.is_empty() {
        needing.changed.clear();
        needing.removed.clear();
    }
    removed_meshes.clear();
    removed_wireframes.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::pbr::wireframe::WireframeMaterial;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<WireframeMaterial>()
            .init_resource::<WireframeConfig>()
            .init_resource::<WireframeEntitiesNeedingSpecialization>()
            .add_systems(PostUpdate, check_drawn_wireframes.after(AssetEventSystems));
        app
    }

    /// Off, the meshes that come or go leave no wireframe to draw again; on, each mesh given
    /// its wireframe is drawn again, and switched off, the wireframes removed are taken.
    #[test]
    fn the_wireframes_are_looked_at_only_while_they_are_drawn() {
        let mut app = app();
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::from(Cuboid::default()));
        let entity = app.world_mut().spawn(Mesh3d(mesh)).id();
        app.update();
        let needing = |app: &App| {
            let needing = app
                .world()
                .resource::<WireframeEntitiesNeedingSpecialization>();
            (needing.changed.clone(), needing.removed.clone())
        };
        assert_eq!(needing(&app), (vec![], vec![]));

        app.world_mut().resource_mut::<WireframeConfig>().global = true;
        let wireframe = app
            .world_mut()
            .resource_mut::<Assets<WireframeMaterial>>()
            .add(WireframeMaterial::default());
        app.world_mut()
            .entity_mut(entity)
            .insert(Mesh3dWireframe(wireframe));
        app.update();
        assert_eq!(needing(&app).0, vec![entity]);

        app.world_mut().resource_mut::<WireframeConfig>().global = false;
        app.world_mut()
            .entity_mut(entity)
            .remove::<Mesh3dWireframe>();
        app.update();
        assert_eq!(needing(&app).1, vec![entity]);
        app.update();
        app.update();
        assert_eq!(needing(&app), (vec![], vec![]));
    }
}
