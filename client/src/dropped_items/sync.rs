//! The server's updates of the dropped items, turned into entities.

use bevy::{light::NotShadowCaster, prelude::*};
use shared::{
    messages::{DroppedItemState, DroppedItemsUpdate, ItemMotions, ItemRemoval},
    players::Player,
    world::{DroppedItemId, DROPPED_ITEM_SIZE},
};

use super::{
    glint::Glints,
    light::ItemCopy,
    mesh::{copies, copy_offset, orb_class, orb_size, ItemLook, ItemLooks, OrbLook},
    DroppedItemEntities, DroppedItemRoot, DroppedItemSpin, FlyingTo, ItemPickedUp,
    UpdatesWhileLoading,
};
use crate::{
    network::{session::SessionOrigin, CurrentPlayerProfile},
    player::interpolation::{Placement, Track},
    state::GameState,
    world::MaterialResource,
};

/// How long an item picked up or merged takes to fly to its target, in seconds.
const FLIGHT_SECONDS: f32 = 0.15;

/// Keeps the updates that come while the game loads, for `apply_dropped_items_updates`.
pub(super) fn keep_updates_while_loading(
    mut updates: MessageReader<DroppedItemsUpdate>,
    mut kept: ResMut<UpdatesWhileLoading>,
) {
    kept.0.extend(updates.read().cloned());
}

pub(super) fn apply_dropped_items_updates(
    mut commands: Commands,
    (mut updates, mut motions): (
        MessageReader<DroppedItemsUpdate>,
        MessageReader<ItemMotions>,
    ),
    mut kept: ResMut<UpdatesWhileLoading>,
    mut entities: ResMut<DroppedItemEntities>,
    mut looks: ResMut<ItemLooks>,
    (mut orb_look, mut orb_materials, mut glints): (
        ResMut<OrbLook>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<Glints>,
    ),
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<MaterialResource>,
    images: Res<Assets<Image>>,
    mut roots: Query<(&mut DroppedItemRoot, &Transform)>,
    players: Query<(Entity, &Player)>,
    (profile, origin): (Res<CurrentPlayerProfile>, Option<Res<SessionOrigin>>),
    mut picked_up: MessageWriter<ItemPickedUp>,
) {
    // Those kept while the game loaded first. The last of them may be read again from the
    // messages, which is harmless: an update tells where items are, or that they are gone.
    let kept = std::mem::take(&mut kept.0);
    for update in kept.iter().chain(updates.read()) {
        // The upserts first: an item may merge into one this update tells of
        for (id, state) in &update.upserts {
            let is_orb = state.experience > 0;
            let copies = if is_orb {
                orb_class(state.experience) as usize
            } else {
                copies(state.stack.nb)
            };
            let mut shown_at = state.position;
            if let Some(entity) = entities.0.remove(id) {
                if let Ok((mut root, transform)) = roots.get_mut(entity) {
                    follow_update(&mut root, update.tick, state);
                    if root.copies == copies {
                        entities.0.insert(*id, entity);
                        continue;
                    }
                    // A stack that grew or shrank is drawn again, from where it was shown
                    shown_at = transform.translation;
                }
                commands.entity(entity).despawn();
            }
            if is_orb {
                let (mesh, material) = orb_look.get(&mut meshes, &mut orb_materials);
                let size = orb_size(copies as u32);
                let (root, spin) = roots_of(*id, (update.tick, state), copies, size, shown_at);
                let entity = commands
                    .spawn(root)
                    .with_child((
                        spin,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        NotShadowCaster,
                    ))
                    .id();
                entities.0.insert(*id, entity);
                continue;
            }
            let Some(look) = looks.get(state.stack.item_id, &materials, &mut meshes, &images)
            else {
                continue;
            };
            let glint = state
                .stack
                .is_enchanted()
                .then_some((&mut *glints, &mut *orb_materials));
            let entity = spawn_item(
                &mut commands,
                *id,
                (update.tick, state),
                &look,
                copies,
                shown_at,
                glint,
            );
            entities.0.insert(*id, entity);
        }

        for (id, removal) in &update.removals {
            let Some(entity) = entities.0.remove(id) else {
                continue;
            };
            let target = match removal {
                ItemRemoval::Gone => None,
                ItemRemoval::PickedUp(player_id) => {
                    if *player_id == profile.id_in(origin.as_deref()) {
                        let orb = roots.get(entity).is_ok_and(|(root, _)| root.orb);
                        picked_up.write(ItemPickedUp { orb });
                    }
                    players
                        .iter()
                        .find(|(_, player)| player.id == *player_id)
                        .map(|(entity, _)| entity)
                }
                ItemRemoval::Merged(into) => entities.0.get(into).copied(),
            };
            match target {
                Some(target) => {
                    commands
                        .entity(entity)
                        .remove::<DroppedItemRoot>()
                        .insert(FlyingTo {
                            target,
                            seconds_left: FLIGHT_SECONDS,
                        });
                }
                None => commands.entity(entity).despawn(),
            }
        }
    }
    // Where the items that only move are, after the states: one not held, or of a tick not
    // after its last, is dropped
    for motions in motions.read() {
        for motion in &motions.items {
            let Some(entity) = entities.0.get(&motion.id) else {
                continue;
            };
            if let Ok((mut root, _)) = roots.get_mut(*entity) {
                root.track.push(Placement {
                    tick: motions.tick,
                    position: motion.position,
                    rotation: Quat::IDENTITY,
                    passes: motion.passes,
                });
            }
        }
    }
}

/// Takes the update `state` of the item `root` as of the server's tick `tick`: the item is
/// drawn on to there (`animate::follow_the_server`), but one that went through a portal since
/// the last update (`DroppedItemState::passes`) is put there at once, rather than eased across
/// the gap between the portals.
fn follow_update(root: &mut DroppedItemRoot, tick: u64, state: &DroppedItemState) {
    root.track.push(placement(tick, state));
}

/// Where `state` says an item is at the server's tick `tick`.
fn placement(tick: u64, state: &DroppedItemState) -> Placement {
    Placement {
        tick,
        position: state.position,
        rotation: Quat::IDENTITY,
        passes: state.passes,
    }
}

/// The entity of an item `size` wide shown at `shown_at`, and the child that turns and bobs.
fn roots_of(
    id: DroppedItemId,
    (tick, state): (u64, &DroppedItemState),
    copies: usize,
    size: f32,
    shown_at: Vec3,
) -> (impl Bundle, impl Bundle) {
    let spin = DroppedItemSpin {
        // The golden angle spreads the phases of the ids evenly
        phase: id as f32 * 2.399_963,
        // A look bigger than the box would sink into the ground
        lift: (size - DROPPED_ITEM_SIZE).max(0.0) / 2.0,
    };
    // An orb is one mesh, scaled here
    let scale = if state.experience > 0 { size } else { 1.0 };
    (
        (
            Name::new(format!("Dropped item {id}")),
            DroppedItemRoot {
                track: {
                    let mut track = Track::default();
                    track.push(placement(tick, state));
                    track
                },
                copies,
                orb: state.experience > 0,
                item: (state.experience == 0).then_some(state.stack.item_id),
            },
            Transform::from_translation(shown_at),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
        ),
        (
            spin,
            Transform::from_scale(Vec3::splat(scale)),
            Visibility::default(),
        ),
    )
}

/// An item shown at `shown_at`, which then moves to where the server says it is, with as
/// many copies of its look as its stack shows, each with its glint if `glint` is given.
fn spawn_item(
    commands: &mut Commands,
    id: DroppedItemId,
    state: (u64, &DroppedItemState),
    look: &ItemLook,
    copies: usize,
    shown_at: Vec3,
    mut glint: Option<(&mut Glints, &mut Assets<StandardMaterial>)>,
) -> Entity {
    let size = look.size();
    let (root, spin) = roots_of(id, state, copies, size, shown_at);
    commands
        .spawn(root)
        .with_children(|root| {
            root.spawn(spin).with_children(|spin| {
                for index in 0..copies {
                    let transform = Transform::from_translation(copy_offset(index) * size)
                        .with_scale(Vec3::splat(size));
                    let mut copy = match look {
                        ItemLook::Cube(mesh, material) => spin.spawn((
                            ItemCopy,
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            transform,
                        )),
                        ItemLook::Sprite(mesh, material) => spin.spawn((
                            ItemCopy,
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            transform,
                        )),
                    };
                    if let Some((glints, materials)) = glint.as_mut() {
                        if let Some(glint) = glints.of(look, (), materials) {
                            copy.with_child(glint);
                        }
                    }
                }
            });
        })
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{ItemId, ItemStack};

    fn state(position: Vec3, passes: u32) -> DroppedItemState {
        DroppedItemState {
            stack: ItemStack {
                item_id: ItemId::Dirt,
                item_type: ItemId::Dirt.get_default_type(),
                nb: 1,
            },
            position,
            velocity: Vec3::new(-8.0, 0.0, 0.0),
            passes,
            experience: 0,
        }
    }

    #[test]
    fn an_item_that_went_through_a_portal_is_put_on_the_other_side_at_once() {
        use crate::player::interpolation::placed;
        let shown = Vec3::new(1.0, 64.2, -0.5);
        let mut root = DroppedItemRoot {
            track: Track::default(),
            copies: 1,
            orb: false,
            item: Some(ItemId::Dirt),
        };
        follow_update(&mut root, 3, &state(shown, 0));

        // A fall on the same side is eased between the ticks
        follow_update(&mut root, 6, &state(shown - Vec3::Y * 0.4, 0));
        let (eased, _) = placed(&root.track, Some(4.5)).unwrap();
        assert!((eased - (shown - Vec3::Y * 0.2)).length() < 1e-5, "{eased}");

        // Out of a portal a block away, closer than an item ever jumps by itself
        let out = Vec3::new(2.4, 64.6, 0.5);
        follow_update(&mut root, 9, &state(out, 1));
        assert_eq!(placed(&root.track, Some(7.0)).unwrap().0, out);
    }

    #[test]
    fn the_updates_that_come_while_the_game_loads_are_kept_for_it() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(GameState::PreGameLoading)
            .add_plugins(super::super::dropped_items_plugin);
        let update = DroppedItemsUpdate {
            tick: 12,
            upserts: vec![(7, state(Vec3::new(3.5, 64.2, -1.5), 0))],
            removals: Vec::new(),
        };
        app.world_mut().write_message(update.clone());
        // Long after the message is gone
        for _ in 0..5 {
            app.update();
        }
        let kept = &app.world().resource::<UpdatesWhileLoading>().0;
        assert_eq!(kept, &vec![update]);
    }
}
