//! The items lying in the world, as the server tells of them: a small block, or a picture of
//! the item, that turns and bobs where it lies, falls and slides on the timeline of the other
//! players (`interpolation`), and flies to the player who picks it up. An enchanted item glints
//! (`glint`), there and in the hands.

use bevy::prelude::*;
use shared::{
    messages::{DroppedItemsUpdate, ItemMotions},
    world::DroppedItemId,
};
use std::collections::HashMap;

use crate::player::interpolation::{Placement, Track};

use crate::state::GameState;

mod animate;
pub(crate) mod glint;
pub(crate) mod light;
pub(crate) mod mesh;
mod sync;

/// The local player picked up an item, or an orb of experience.
#[derive(Message, Debug, Clone, Copy)]
pub struct ItemPickedUp {
    /// Whether it was an orb of experience.
    pub orb: bool,
}

/// An item lying in the world. It is drawn by its children, which `animate` turns and bobs.
#[derive(Component, Debug)]
pub(crate) struct DroppedItemRoot {
    /// Where the server said the item was at the last ticks, and how many portals it went
    /// through, which it is drawn between (`animate::follow_the_server`).
    track: Track<Placement>,
    /// The copies of the item drawn, which tell how big the stack is; the size of an orb
    /// (`mesh::orb_class`).
    copies: usize,
    /// Whether it is an orb of experience.
    orb: bool,
    /// The item drawn, `None` for an orb, which glows by itself.
    item: Option<shared::world::ItemId>,
}

/// The child of a `DroppedItemRoot` that turns and bobs, and holds the meshes.
#[derive(Component, Debug)]
struct DroppedItemSpin {
    /// Where in its turn and bob the item starts, so that neighbours do not move in step.
    phase: f32,
    /// How high the centre of the meshes is above the centre of the item's box when at rest.
    lift: f32,
}

/// An item that is no longer on the ground: it flies to `target`, then is gone.
#[derive(Component, Debug)]
struct FlyingTo {
    target: Entity,
    seconds_left: f32,
}

/// The entity of each item the server told of.
#[derive(Resource, Default, Debug)]
pub(crate) struct DroppedItemEntities(HashMap<DroppedItemId, Entity>);

impl DroppedItemEntities {
    /// The ids of the items drawn.
    pub(crate) fn ids(&self) -> Vec<DroppedItemId> {
        self.0.keys().copied().collect()
    }
}

/// The updates that came while the game loaded, applied once it is entered: a message lives two
/// frames, and the server tells of an item that lies still only once, so one lost there would
/// never be shown (the inventory of a player who died while its client loaded).
#[derive(Resource, Default, Debug)]
struct UpdatesWhileLoading(Vec<DroppedItemsUpdate>);

pub fn dropped_items_plugin(app: &mut App) {
    app.add_message::<DroppedItemsUpdate>()
        .add_message::<ItemMotions>()
        .add_message::<ItemPickedUp>()
        .init_resource::<DroppedItemEntities>()
        .init_resource::<UpdatesWhileLoading>()
        .init_resource::<mesh::ItemLooks>()
        // made from the looks of the blocks and the properties of the items
        .add_systems(
            Update,
            mesh::forget_item_looks
                .run_if(resource_exists_and_changed::<crate::world::content::ContentGeneration>),
        )
        .init_resource::<mesh::OrbLook>()
        .init_resource::<glint::Glints>()
        .init_resource::<light::ChunkLights>()
        .init_resource::<crate::world::lighting::WorldSurfaces>()
        .add_systems(
            Update,
            (
                sync::apply_dropped_items_updates,
                animate::follow_the_server,
                animate::spin_and_bob,
                animate::fly_to_target,
                light::light_dropped_items,
                light::show_item_lights,
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        // After the glints spawned in `Update` are in the world, before asset events are drained
        .add_systems(
            PostUpdate,
            glint::shimmer
                .before(bevy::asset::AssetEventSystems)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            |mut kept: ResMut<UpdatesWhileLoading>| kept.0.clear(),
        )
        .add_systems(
            Update,
            sync::keep_updates_while_loading.run_if(in_state(GameState::PreGameLoading)),
        )
        // The entities go with the game state; the ids are those of the session that ended
        .add_systems(
            OnExit(GameState::Game),
            |mut entities: ResMut<DroppedItemEntities>, mut lights: ResMut<light::ChunkLights>| {
                entities.0.clear();
                *lights = default();
            },
        );
}
