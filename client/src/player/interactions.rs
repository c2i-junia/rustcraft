use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_pressed;
use crate::mob::Mob;
use crate::network::buffered_client::{CurrentFrameInputs, PlayerTickInputsBuffer};
use crate::portal::shot::ShotFired;
use crate::state::KeyMap;
use crate::ui::hud::accessory_feedback::BuckleUsed;
use crate::ui::hud::claude::pilot::ClaudePilot;
use crate::ui::hud::{InventoryRoot, UIMode};
use crate::world::prediction::BlockPredictionLedger;
use crate::world::{BlockChanged, ClientWorldMap};
use bevy::color::palettes::css::WHITE;
use bevy::math::bounding::Aabb3d;
use bevy::prelude::*;
use shared::messages::NetworkAction;
use shared::players::blocks::{
    aim, held_item, simulate_player_block_interactions, CallerType, PORTAL_GUN_REACH,
};
use shared::players::consumption::consumed_since;
use shared::players::inventory::{
    simulate_inventory_actions, InventoryAction, InventoryActionOutcome,
};
use shared::players::{melee, Inventory, Player, ViewMode};
use shared::world::{
    aabb_ray_hit, BlockData, BlockId, FaceDirection, FaceDirectionExt, ItemId, Portals,
};

use super::sim_clock::LatchedInput;
use super::CurrentPlayerMarker;

/// Outlines the block the player aims at, at every frame: the interactions with it run at the
/// fixed steps only (`handle_block_interactions`). Not that of a staff, which casts where the
/// glyph points, nor of a photo camera, which shoots what the screen shows, nor behind a dialog,
/// nor in the Architect mode, which outlines what it aims at (`crate::world_edit`).
pub fn outline_aimed_block(
    player: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    camera: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    world_map: Res<ClientWorldMap>,
    (ui_mode, view_mode): (Res<UIMode>, Res<ViewMode>),
    frame_inputs: Res<CurrentFrameInputs>,
    architect: Option<Res<crate::world_edit::Architect>>,
    mut gizmos: Gizmos,
) {
    if *ui_mode != UIMode::Closed || architect.is_some_and(|architect| architect.on) {
        return;
    }
    let (Ok((player, player_transform)), Ok(camera_transform)) = (player.single(), camera.single())
    else {
        return;
    };
    let holding = held_item(player, &frame_inputs.0);
    if holding.is_some_and(|item| shared::players::spells::is_staff(item) || item == ItemId::Camera)
    {
        return;
    }
    let camera_transform = &view_mode.look(camera_transform);
    let Some(target) = aim(
        &world_map.blocks,
        camera_transform,
        &player_transform.translation,
        *view_mode,
        holding,
    ) else {
        return;
    };
    if is_outlined(
        target.position,
        target.face,
        player_transform.translation,
        holding,
        world_map.blocks.portals(),
    ) {
        let center = (target.bbox.max + target.bbox.min) / 2.0;
        let size = target.bbox.max - target.bbox.min;
        gizmos.cube(
            Transform::from_translation(center.into()).with_scale(size.into()),
            WHITE,
        );
    }
}

/// While a mouse button is held on the block the player aims at, predicts breaking it or
/// placing a block against it, and reports the blocks that changed; at the fixed steps, with
/// the buttons of the frames since the last one (`LatchedInput`). A right
/// click on a crafting table, a chest or a furnace opens it instead, unless the player sneaks
/// or holds the portal gun, whose shots it fires (`ShotFired`).
/// Holding an empty bucket, the player aims at the water sources too. A left click on a mob or
/// another player in reach before the block is a blow on it, which the server judges: the block
/// behind is not hit, in the prediction as in the server (`server::mob::combat`).
pub fn handle_block_interactions(
    mut player_query: Query<(&mut Player, &Transform), With<CurrentPlayerMarker>>,
    camera_query: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    world_map: ResMut<ClientWorldMap>,
    (mouse_input, latched): (Res<ButtonInput<MouseButton>>, Option<Res<LatchedInput>>),
    mut pressed_in_ui: Local<Vec<MouseButton>>,
    (keyboard_input, key_map, pilot): (
        Res<ButtonInput<KeyCode>>,
        Res<KeyMap>,
        Option<Res<ClaudePilot>>,
    ),
    (mobs, others): (
        Query<(&Mob, &Transform), (Without<CameraController>, Without<CurrentPlayerMarker>)>,
        Query<&Player, Without<CurrentPlayerMarker>>,
    ),
    mut inventory_root: Query<&mut Visibility, With<InventoryRoot>>,
    ui_mode: Res<UIMode>,
    view_mode: Res<ViewMode>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut block_changes: MessageWriter<BlockChanged>,
    (mut shots, mut buckles): (MessageWriter<ShotFired>, MessageWriter<BuckleUsed>),
    (mut ledger, tick_buffer, clock): (
        Option<ResMut<BlockPredictionLedger>>,
        Option<Res<PlayerTickInputsBuffer>>,
        Option<Res<super::sim_clock::SimClock>>,
    ),
) {
    // The buttons and keys of this frame, and those of the frames since the last step
    // While Claude holds the hand, none: its clicks are in the frame (`ClaudePilot`), and played
    // over a dialog too, the drawer where the player talks to it
    let piloted = pilot.is_some_and(|pilot| pilot.holds());
    let (mouse_input, keyboard_input) = match latched.as_deref() {
        _ if piloted => (ButtonInput::default(), ButtonInput::default()),
        Some(latched) => (latched.mouse(&mouse_input), latched.keys(&keyboard_input)),
        None => (mouse_input.clone(), keyboard_input.clone()),
    };
    // A button pressed over a UI, to close it for instance, is not for the world: it is ignored
    // until released
    if *ui_mode != UIMode::Closed && !piloted {
        for button in mouse_input.get_pressed() {
            if !pressed_in_ui.contains(button) {
                pressed_in_ui.push(*button);
            }
        }
        frame_inputs.0.inputs.insert(NetworkAction::LowerBow);
        return;
    }
    pressed_in_ui.retain(|button| mouse_input.pressed(*button));
    let held = |button| mouse_input.pressed(button) && !pressed_in_ui.contains(&button);
    let (Ok((mut player, player_transform)), Ok(camera_transform)) =
        (player_query.single_mut(), camera_query.single())
    else {
        return;
    };
    let world_map = world_map.into_inner();
    // The buttons of a staff in hand trace and cast (`crate::spells`), those of a photo camera
    // raise it and shoot (`crate::photo`): no block is hit, opened or placed with them
    let wields = held_item(&player, &frame_inputs.0)
        .is_some_and(|item| shared::players::spells::is_staff(item) || item == ItemId::Camera);
    let held = |button| !wields && held(button);
    // The player aims the way it looks, which the camera in front of it does not
    let camera_transform = &view_mode.look(camera_transform);

    // A right click, sneaking, on a donkey or a mule of the player opens the chest on its back;
    // on a minecart with a chest, it opens its chest
    let sneaking = is_action_pressed(GameAction::FlyDown, &keyboard_input, &key_map)
        || (piloted && frame_inputs.0.is_pressed(NetworkAction::SneakOrFlyDown));
    // Aimed at the grid of a vehicle nearer than at the world, the clicks go to the grid
    // (`vehicles::building`), predicted on the copy of it here, which the server's news restate
    frame_inputs.0.deck_frame = shared::vehicles::aboard::frame_for(&player, &world_map.blocks);
    if let Some(frame) =
        shared::vehicles::building::aims_at_grid(&player, &world_map.blocks, &frame_inputs.0)
    {
        for (button, action) in [
            (MouseButton::Left, NetworkAction::LeftClick),
            (MouseButton::Right, NetworkAction::RightClick),
        ] {
            if held(button) {
                frame_inputs.0.inputs.insert(action);
            }
        }
        if sneaking {
            frame_inputs.0.inputs.insert(NetworkAction::SneakOrFlyDown);
        }
        let slots = player.inventory.inner.clone();
        let input = frame_inputs.0.clone();
        shared::vehicles::building::interact_on_grid(
            &mut player,
            &mut world_map.blocks,
            &input,
            frame,
            |player, grid, action| {
                simulate_player_block_interactions(player, grid, action, CallerType::Client)
            },
        );
        let consumed = consumed_since(&slots, &player.inventory);
        frame_inputs.0.consumed.extend(consumed);
        return;
    }
    if !wields
        && mouse_input.just_pressed(MouseButton::Right)
        && !pressed_in_ui.contains(&MouseButton::Right)
    {
        let eye = match *view_mode {
            ViewMode::FirstPerson => camera_transform.translation,
            ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player_transform.translation,
        };
        let ray = Ray3d::new(eye, camera_transform.forward());
        let block = aim(
            &world_map.blocks,
            camera_transform,
            &player_transform.translation,
            *view_mode,
            None,
        )
        .map(|target| target.bbox);
        let pack = aimed_pack(ray, block, &player.name, sneaking, mobs.iter());
        if let Some(id) = pack {
            frame_inputs
                .0
                .inventory_actions
                .push(InventoryAction::OpenPack(id));
            if let Ok(mut visibility) = inventory_root.single_mut() {
                *visibility = Visibility::Visible;
            }
            return;
        }
    }

    let Some(target) = aim(
        &world_map.blocks,
        camera_transform,
        &player_transform.translation,
        *view_mode,
        held_item(&player, &frame_inputs.0),
    ) else {
        // Food is eaten wherever the player looks, and a mob is hit in front of the sky
        for (button, action) in [
            (MouseButton::Left, NetworkAction::LeftClick),
            (MouseButton::Right, NetworkAction::RightClick),
        ] {
            if held(button) {
                frame_inputs.0.inputs.insert(action);
            }
        }
        // The server simulates every input, and so does the prediction: the buttons the
        // simulation remembers, which the portal gun shoots on the press of, stay the same
        let slots = player.inventory.inner.clone();
        let interactions = simulate_player_block_interactions(
            &mut player,
            &mut world_map.blocks,
            &frame_inputs.0,
            CallerType::Client,
        );
        // a food eaten
        let consumed = consumed_since(&slots, &player.inventory);
        frame_inputs.0.consumed.extend(consumed);
        buckles.write_batch(interactions.buckles.into_iter().map(BuckleUsed));
        let fired = interactions.shots;
        let shooter = player.id;
        shots.write_batch(
            fired
                .into_iter()
                .map(|shot| ShotFired::predicted(shooter, shot)),
        );
        return;
    };

    let holding = held_item(&player, &frame_inputs.0);
    if held(MouseButton::Left) {
        frame_inputs.0.inputs.insert(NetworkAction::LeftClick);
    }
    // The simulation must see the sneak key, which decides between opening and placing
    if sneaking {
        frame_inputs.0.inputs.insert(NetworkAction::SneakOrFlyDown);
    }
    let block = world_map
        .blocks
        .get_block(target.position)
        .map(|block| block.id);
    let opens = opened(block, target.position, holding)
        .filter(|_| !wields && !sneaking && mouse_input.just_pressed(MouseButton::Right))
        // The click is for the villager in front of it, whom the server has trade
        .filter(|_| {
            let eye = match *view_mode {
                ViewMode::FirstPerson => camera_transform.translation,
                ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player_transform.translation,
            };
            let ray = Ray3d::new(eye, camera_transform.forward());
            !mobs
                .iter()
                .filter(|(mob, _)| mob.kind.is_villager())
                .any(|(mob, at)| is_before(ray, at.translation, mob.kind.size(), target.bbox))
        });
    if let Some(open) = opens {
        frame_inputs.0.inventory_actions.push(open);
        if let Ok(mut visibility) = inventory_root.single_mut() {
            *visibility = Visibility::Visible;
        }
    } else if held(MouseButton::Right) {
        frame_inputs.0.inputs.insert(NetworkAction::RightClick);
    }

    // The aimed block, and the cell a block placed against it takes
    let touched = [target.position, target.position + target.face.to_ivec3()];
    let before = touched.map(|position| world_map.blocks.get_block(position).copied());
    let cracked = world_map.blocks.cracks().progress(target.position);
    let slots = player.inventory.inner.clone();

    // A blow on what stands before the block is not for the block
    let eye = match *view_mode {
        ViewMode::FirstPerson => camera_transform.translation,
        ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player_transform.translation,
    };
    let ray = Ray3d::new(eye, camera_transform.forward());
    let reach = melee::reach(holding);
    let riding = player.riding.as_ref().map(|riding| riding.mob);
    let strikes = frame_inputs.0.is_pressed(NetworkAction::LeftClick)
        && mobs
            .iter()
            .filter(|(mob, _)| !mob.kind.is_projectile() && Some(mob.id) != riding)
            .map(|(mob, at)| (at.translation, mob.kind.size() * mob.scale))
            .chain(others.iter().filter(|other| !other.is_dead()).map(|other| {
                let size = Vec3::new(other.width, other.height, other.width);
                (other.position, size)
            }))
            .any(|(centre, size)| is_struck(ray, centre, size, target.bbox, reach));
    let mut spared;
    let input = if strikes {
        spared = frame_inputs.0.clone();
        spared.inputs.remove(&NetworkAction::LeftClick);
        &spared
    } else {
        &frame_inputs.0
    };
    let interactions = simulate_player_block_interactions(
        &mut player,
        &mut world_map.blocks,
        input,
        CallerType::Client,
    );
    buckles.write_batch(interactions.buckles.into_iter().map(BuckleUsed));
    let fired = interactions.shots;
    let shooter = player.id;
    shots.write_batch(
        fired
            .into_iter()
            .map(|shot| ShotFired::predicted(shooter, shot)),
    );

    // What the prediction used up (a block placed, a bucket poured), replayed on the
    // inventories of the server until it acknowledges the frame (`player::update`)
    let consumed = consumed_since(&slots, &player.inventory);
    frame_inputs.0.consumed.extend(consumed);

    // The cells it changed are pending until the server acknowledges the last input of the
    // frame, whose block updates restate the first of them (`world::prediction`)
    let last_seq = frame_last_seq(tick_buffer.as_deref(), clock.as_deref());
    for (position, before) in touched.into_iter().zip(before) {
        let after = world_map.blocks.get_block(position).copied();
        if after != before {
            block_changes.write(BlockChanged {
                position,
                before,
                after,
                by_local_player: true,
            });
            if let Some(ledger) = ledger.as_deref_mut() {
                ledger.predict(position, last_seq);
            }
            frame_inputs.0.predicted_block.get_or_insert(position);
        }
    }
    // A hit that cracks the block further: the client predicts its cracks ahead of the server's
    // (`BlockPredictionLedger::takes_crack`), and it is heard as the hits of the server once were
    let progress = world_map.blocks.cracks().progress(target.position);
    if progress > cracked {
        if let Some(ledger) = ledger.as_deref_mut() {
            ledger.hit(target.position, last_seq);
        }
        if let Some(block) = world_map.blocks.get_block(target.position).copied() {
            let at = |breaking_progress| BlockData {
                breaking_progress,
                ..block
            };
            block_changes.write(BlockChanged {
                position: target.position,
                before: Some(at(cracked)),
                after: Some(at(progress)),
                by_local_player: true,
            });
        }
    }
}

/// The number the last input of this frame takes (`SimClock::last_step_seq`): one step after
/// the last queued without a clock.
fn frame_last_seq(
    buffer: Option<&PlayerTickInputsBuffer>,
    clock: Option<&super::sim_clock::SimClock>,
) -> u32 {
    let last = buffer.map_or(0, |buffer| buffer.last_seq);
    match clock {
        Some(clock) => clock.last_step_seq(last),
        None => last.wrapping_add(1).max(1),
    }
}

/// How far from the eye of the player a chest on the back of a donkey is opened, in blocks.
const PACK_REACH: f32 = 3.5;

/// The donkey or mule of the player named `name` carrying a chest that `ray` meets first, within
/// `PACK_REACH` and before `block`.
fn aimed_pack<'a>(
    ray: Ray3d,
    block: Option<Aabb3d>,
    name: &str,
    sneaking: bool,
    mobs: impl Iterator<Item = (&'a Mob, &'a Transform)>,
) -> Option<shared::world::MobId> {
    let direction = ray.direction.as_vec3();
    let distance = |hitbox: &Aabb3d| {
        aabb_ray_hit(hitbox, &ray.origin, &direction, &direction.recip())
            .map(|(hit, _)| hit.distance(ray.origin))
    };
    let block = block.as_ref().and_then(distance).unwrap_or(f32::INFINITY);
    mobs.filter_map(|(mob, at)| {
        let hit = distance(&Aabb3d::new(
            at.translation,
            mob.kind.size() * mob.scale / 2.0,
        ))?;
        Some((mob, hit))
    })
    .filter(|&(_, hit)| hit <= PACK_REACH && hit < block)
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(mob, _)| mob)
    .filter(|mob| {
        mob.kind == shared::world::MobKind::ChestMinecart
            || (sneaking && mob.chested && mob.owner.as_deref() == Some(name))
    })
    .map(|mob| mob.id)
}

/// Whether `ray` meets the box of `size` centred on `centre` before `block`.
fn is_before(ray: Ray3d, centre: Vec3, size: Vec3, block: Aabb3d) -> bool {
    let direction = ray.direction.as_vec3();
    let distance = |hitbox: &Aabb3d| {
        aabb_ray_hit(hitbox, &ray.origin, &direction, &direction.recip())
            .map(|(hit, _)| hit.distance(ray.origin))
    };
    distance(&Aabb3d::new(centre, size / 2.0))
        .is_some_and(|mob| distance(&block).is_none_or(|block| mob < block))
}

/// Whether `ray` meets the box of `size` centred on `centre` within `reach` and before `block`:
/// a blow on what the box holds, not on the block.
fn is_struck(ray: Ray3d, centre: Vec3, size: Vec3, block: Aabb3d, reach: f32) -> bool {
    let direction = ray.direction.as_vec3();
    let distance = |hitbox: &Aabb3d| {
        aabb_ray_hit(hitbox, &ray.origin, &direction, &direction.recip())
            .map(|(hit, _)| hit.distance(ray.origin))
    };
    distance(&Aabb3d::new(centre, size / 2.0))
        .is_some_and(|hit| hit <= reach && distance(&block).is_none_or(|block| hit < block))
}

/// What a right click on `block`, at `position`, opens, the player holding `held`: a crafting
/// table, a chest or a furnace. Nothing with the portal gun held: the click shoots the orange
/// portal, at a container as at any block.
fn opened(
    block: Option<BlockId>,
    position: IVec3,
    held: Option<ItemId>,
) -> Option<InventoryAction> {
    if held == Some(ItemId::PortalGun) {
        return None;
    }
    match block {
        Some(BlockId::CraftingTable) => Some(InventoryAction::OpenCraftingTable(position)),
        Some(BlockId::EngravingTable) => Some(InventoryAction::OpenEngravingTable(position)),
        Some(BlockId::Anvil) => Some(InventoryAction::OpenAnvil(position)),
        Some(BlockId::Chest | BlockId::Barrel | BlockId::Ejector | BlockId::Funnel) => {
            Some(InventoryAction::OpenChest(position))
        }
        Some(
            BlockId::Furnace
            | BlockId::LitFurnace
            | BlockId::Alembic
            | BlockId::CombustionGenerator
            | BlockId::LitCombustionGenerator
            | BlockId::InductionFurnace
            | BlockId::LitInductionFurnace
            | BlockId::AirGenerator
            | BlockId::LitAirGenerator
            | BlockId::Still,
        ) => Some(InventoryAction::OpenFurnace(position)),
        // the player's own chest, the same from every ender chest (`ENDER_CHEST_PACK`)
        Some(BlockId::EnderChest) => {
            Some(InventoryAction::OpenPack(shared::world::ENDER_CHEST_PACK))
        }
        _ => None,
    }
}

/// How far from the player an aimed block is outlined, but with the portal gun: as far as the
/// rays of every item but the gun go.
const OUTLINE_DISTANCE: f32 = 20.0;

/// Whether the block at `position`, aimed at on its face `face` by the player whose centre is
/// `player`, is outlined: within `OUTLINE_DISTANCE` of it, or the reach of the portal gun while
/// it is held, and not on the face of an open portal, where the view through it is seen.
/// Distances go from the centre of the player to that of the block, as the reaches do.
fn is_outlined(
    position: IVec3,
    face: FaceDirection,
    player: Vec3,
    held: Option<ItemId>,
    portals: &Portals,
) -> bool {
    let distance = if held == Some(ItemId::PortalGun) {
        PORTAL_GUN_REACH
    } else {
        OUTLINE_DISTANCE
    };
    (position.as_vec3() + 0.5).distance(player) <= distance && !portals.opens(position, face)
}

/// What one inventory action of the local player did, as predicted when the player made it.
/// Replays of the reconciliation are not reported: each action is reported once, which the
/// sounds and the shake of a refused slot rely on.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct InventoryActionPredicted(pub InventoryActionOutcome);

/// Predicts the inventory actions of the frame on the local player, shows the result, and
/// reports what each action did.
pub fn predict_inventory_system(
    mut player: Query<&mut Player, With<CurrentPlayerMarker>>,
    frame_inputs: Res<CurrentFrameInputs>,
    mut world_map: ResMut<ClientWorldMap>,
    mut inventory: ResMut<Inventory>,
    mut predicted: MessageWriter<InventoryActionPredicted>,
) {
    let Ok(mut player) = player.single_mut() else {
        return;
    };
    if frame_inputs.0.inventory_actions.is_empty() {
        return;
    }
    let outcomes = simulate_inventory_actions(
        &mut player,
        &mut world_map.blocks,
        &frame_inputs.0,
        CallerType::Client,
    );
    inventory.clone_from(&player.inventory);
    predicted.write_batch(outcomes.into_iter().map(InventoryActionPredicted));
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::inventory::{InventoryActionOutcome, InventoryRefusal};
    use shared::world::{ItemId, ItemStack, Portal, PortalColor};

    #[test]
    fn the_prediction_reports_each_inventory_action_of_the_frame() {
        let mut app = App::new();
        app.add_message::<InventoryActionPredicted>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<CurrentFrameInputs>()
            .insert_resource(Inventory::new())
            .add_systems(Update, predict_inventory_system);
        let dirt = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 5,
        };
        let mut player = Player::default();
        player.inventory.inner.insert(0, dirt);
        app.world_mut().spawn((player, CurrentPlayerMarker {}));
        let actions = &mut app
            .world_mut()
            .resource_mut::<CurrentFrameInputs>()
            .into_inner()
            .0
            .inventory_actions;
        actions.extend([
            InventoryAction::LeftClickSlot(0),
            InventoryAction::TakeCraftResult,
        ]);

        app.update();

        let reported: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<InventoryActionPredicted>>()
            .drain()
            .map(|predicted| predicted.0)
            .collect();
        assert_eq!(
            reported,
            [
                InventoryActionOutcome {
                    action: InventoryAction::LeftClickSlot(0),
                    held_before: None,
                    held_after: Some(dirt),
                    result: Ok(()),
                    thrown: None,
                    smelted: None,
                    dropped: Vec::new(),
                    crafted: None,
                },
                InventoryActionOutcome {
                    action: InventoryAction::TakeCraftResult,
                    held_before: Some(dirt),
                    held_after: Some(dirt),
                    result: Err(InventoryRefusal::NoRecipe),
                    thrown: None,
                    smelted: None,
                    dropped: Vec::new(),
                    crafted: None,
                },
            ]
        );
    }

    #[test]
    fn a_right_click_opens_a_container_but_with_the_portal_gun_held() {
        let at = IVec3::new(3, 64, -2);
        for (block, open) in [
            (
                BlockId::CraftingTable,
                InventoryAction::OpenCraftingTable(at),
            ),
            (BlockId::Chest, InventoryAction::OpenChest(at)),
            (BlockId::Furnace, InventoryAction::OpenFurnace(at)),
            (BlockId::LitFurnace, InventoryAction::OpenFurnace(at)),
            (BlockId::Alembic, InventoryAction::OpenFurnace(at)),
            (
                BlockId::CombustionGenerator,
                InventoryAction::OpenFurnace(at),
            ),
            (
                BlockId::LitCombustionGenerator,
                InventoryAction::OpenFurnace(at),
            ),
            (BlockId::InductionFurnace, InventoryAction::OpenFurnace(at)),
            (
                BlockId::LitInductionFurnace,
                InventoryAction::OpenFurnace(at),
            ),
            (BlockId::AirGenerator, InventoryAction::OpenFurnace(at)),
            (BlockId::LitAirGenerator, InventoryAction::OpenFurnace(at)),
            (BlockId::Still, InventoryAction::OpenFurnace(at)),
        ] {
            for held in [None, Some(ItemId::Dirt), Some(ItemId::WaterBucket)] {
                assert_eq!(opened(Some(block), at, held), Some(open), "{block:?}");
            }
            // The gun shoots the orange portal instead
            assert_eq!(
                opened(Some(block), at, Some(ItemId::PortalGun)),
                None,
                "{block:?}"
            );
        }
        assert_eq!(opened(Some(BlockId::Stone), at, None), None);
    }

    #[test]
    fn the_aimed_block_is_outlined_within_20_blocks_or_the_reach_of_a_held_gun() {
        let player = Vec3::new(0.5, 0.5, 0.5);
        let none = Portals::default();
        let outlined = |distance: i32, held| {
            is_outlined(
                IVec3::new(0, 0, -distance),
                FaceDirection::PlusZ,
                player,
                held,
                &none,
            )
        };
        for held in [None, Some(ItemId::Dirt)] {
            assert!(outlined(19, held), "{held:?}");
            assert!(!outlined(21, held), "{held:?}");
            assert!(!outlined(31, held), "{held:?}");
        }
        let gun = Some(ItemId::PortalGun);
        let reach = PORTAL_GUN_REACH as i32;
        assert!(outlined(reach - 1, gun));
        assert!(!outlined(reach + 1, gun));
    }

    #[test]
    fn the_face_of_an_open_portal_is_not_outlined() {
        let player = Vec3::new(0.5, 0.5, 5.5);
        let wall = IVec3::new(0, 0, 0);
        let mut portals = Portals::default();
        for color in [PortalColor::Blue, PortalColor::Orange] {
            portals.insert(Portal {
                owner: 1,
                color,
                anchor: IVec3::new(0, 0, if color == PortalColor::Blue { 0 } else { -10 }),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
        // The view through it is seen there, not the wall
        assert!(!is_outlined(
            wall,
            FaceDirection::PlusZ,
            player,
            None,
            &portals
        ));
        // Another face of the same block
        assert!(is_outlined(
            wall,
            FaceDirection::PlusX,
            player,
            None,
            &portals
        ));
        // A lone portal is a wall
        portals.remove(1, PortalColor::Orange);
        assert!(is_outlined(
            wall,
            FaceDirection::PlusZ,
            player,
            None,
            &portals
        ));
    }
}
