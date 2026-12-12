use super::{body_transform, PlayerBody};
use std::collections::{BTreeMap, VecDeque};

use crate::{
    camera::CameraController,
    network::{
        buffered_client::{expected_tick, PlayerTickInputsBuffer},
        session::SessionOrigin,
        CurrentPlayerProfile, TargetServer, TargetServerState, UnacknowledgedInputs,
    },
    player::{
        accessories::WornAccessories,
        armour::Worn,
        hand::{HeldItem, SkinMaterial},
        interpolation::{RemoteMotion, Snapshot},
        model::{skin_material, spawn_player_model, PlayerAnimation},
        off_hand::OffHandItem,
        skin::skin_texture,
        smoothing::VisualErrorOffset,
        spawn_plate, BodyTurn, PlayerLabel,
    },
    state::GameState,
    ui::theme,
    world::{BlockChanged, ClientWorldMap},
};
use bevy::camera::visibility::RenderLayers;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::{
    messages::{
        OwnInventory, OwnMotion, OwnVitals, PlayerFrameInput, PlayerId, PlayerSnapshot,
        PlayerSpawnEvent, PlayerStateView,
    },
    players::{
        blocks::CallerType, ether::lay_bridge, inventory::simulate_inventory_actions,
        movement::simulate_player_movement, Inventory, Player,
    },
    world::ChunkMap,
};

#[derive(Component)]
pub struct CurrentPlayerMarker {}

/// Spawns the players the server announces. The local player also gets the marker the other
/// systems find it by, and the camera takes the orientation the server saved for it.
pub fn spawn_players_system(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    (player_profile, origin): (Res<CurrentPlayerProfile>, Option<Res<SessionOrigin>>),
    mut ev_spawn: MessageReader<PlayerSpawnEvent>,
    mut target_server: ResMut<TargetServer>,
    players: Query<&Player>,
    assets: Res<AssetServer>,
    mut camera_query: Query<(&mut Transform, &mut CameraController), With<Camera>>,
) {
    // Two events of one frame may announce the same player: the query does not see the
    // first one's entity yet
    let mut known: Vec<_> = players.iter().map(|player| player.id).collect();

    for event in ev_spawn.read() {
        if known.contains(&event.id) {
            debug!(
                "Ignored spawn order, player was already there: {}",
                event.id
            );
            continue;
        }
        known.push(event.id);
        info!("Spawning new player object: {}", event.id);

        let is_current_player = event.id == player_profile.id_in(origin.as_deref());
        let player = Player {
            id: event.id,
            name: event.name.clone(),
            position: event.data.position,
            camera_transform: event.data.camera_transform,
            is_flying: event.data.is_flying,
            skin: event.skin.clone(),
            ..default()
        };

        let texture = skin_texture(&event.skin, &assets, &mut images);
        let material = materials.add(skin_material(texture));
        let skin = SkinMaterial(material.clone());
        let height = player.height;
        let body = (
            PlayerBody,
            body_transform(player.height, 1.0),
            Visibility::default(),
        );
        let mut entity = commands.spawn((
            DespawnOnExit(GameState::Game),
            Transform::from_translation(player.position),
            Visibility::default(),
            player,
            Name::new(event.name.clone()),
            PlayerAnimation::default(),
            BodyTurn::default(),
            HeldItem::default(),
            OffHandItem::default(),
            Worn::default(),
            WornAccessories::default(),
            skin,
        ));
        entity.with_children(|parent| {
            parent.spawn(body).with_children(|body| {
                spawn_player_model(body, &mut meshes, material, height, RenderLayers::layer(0));
            });
        });

        if is_current_player {
            target_server.state = TargetServerState::FullyReady;
            entity.insert((CurrentPlayerMarker {}, VisualErrorOffset::default()));

            for (mut transform, mut controller) in camera_query.iter_mut() {
                *transform = event.data.camera_transform;
                *controller = event.data.camera_transform.rotation.into();
            }
        } else {
            // Drawn between the states the server sends (`interpolation`)
            entity.insert(RemoteMotion::default());
        }

        // the local player has no plate: in third person it would sit on the reticle
        let player_entity = entity.id();
        if !is_current_player {
            spawn_player_label(&mut commands, &assets, player_entity, &event.name);
        }
    }
}

/// Takes the player `id` out of the world, with its label: the server said it left. The local
/// player stays, whatever the message says.
pub fn remove_player(world: &mut World, id: PlayerId) {
    let mut players = world.query_filtered::<(Entity, &Player), Without<CurrentPlayerMarker>>();
    let gone: Vec<Entity> = players
        .iter(world)
        .filter(|(_, player)| player.id == id)
        .map(|(entity, _)| entity)
        .collect();
    let mut labels = world.query::<(Entity, &PlayerLabel)>();
    let labels: Vec<Entity> = labels
        .iter(world)
        .filter(|(_, label)| gone.contains(&label.entity))
        .map(|(entity, _)| entity)
        .collect();
    for entity in gone.into_iter().chain(labels) {
        world.despawn(entity);
    }
}

/// The plate floating above a player.
fn spawn_player_label(commands: &mut Commands, assets: &AssetServer, player: Entity, name: &str) {
    spawn_plate(commands, assets, player, name, theme::text(), None);
}

/// The most snapshots held while none is applied (as a world loads): the older ones are
/// dropped, the later ones holding the players as they are now.
const MOST_SNAPSHOTS_HELD: usize = 64;

/// What the server sent of the players and was not applied yet (`network::world`), kept until
/// it is, whatever the state of the game: the views, the inventory and the vitals are sent only
/// when they change, never again, and a view may come before its player.
#[derive(Resource, Default, Debug)]
pub struct PlayerNews {
    /// The snapshots, in the order they came, the latest `MOST_SNAPSHOTS_HELD`.
    pub snapshots: VecDeque<PlayerSnapshot>,
    /// The last view of each player not applied yet.
    pub views: HashMap<PlayerId, PlayerStateView>,
    /// The last inventory of the local player not applied yet.
    pub inventory: Option<OwnInventory>,
    /// The last vitals of the local player not applied yet.
    pub vitals: Option<OwnVitals>,
}

impl PlayerNews {
    pub fn snapshot(&mut self, snapshot: PlayerSnapshot) {
        self.snapshots.push_back(snapshot);
        while self.snapshots.len() > MOST_SNAPSHOTS_HELD {
            self.snapshots.pop_front();
        }
    }
}

/// What the client holds of the state of its own player on the server.
#[derive(Resource, Default, Debug)]
pub struct OwnSync {
    /// The order of the last state of its own player taken (`PlayerSnapshot::own_order`): one
    /// not after it, late or sent twice, is dropped.
    last: Option<(u32, u64)>,
    /// The last inventory the server sent, the inventory being predicted from it.
    base: Option<OwnInventory>,
    /// The last input after which the inventory of the server was still `base`: the inventory
    /// actions of the inputs after it are replayed on it.
    base_holds_through: u32,
    /// The inventories sent but not come yet (`OwnMotion::inventory_seq` after the one of
    /// `base`), with the last input after which each one held.
    coming: BTreeMap<u32, u32>,
    /// Whether the inventory is to be predicted again from `base`.
    stale: bool,
}

impl OwnSync {
    /// The last input of the local player the server simulated, of the last state taken.
    pub fn acknowledged(&self) -> u32 {
        self.last.map_or(0, |(seq, _)| seq)
    }

    /// The state of the local player in `snapshot`, if it is after the last one taken.
    fn take(&mut self, snapshot: &PlayerSnapshot) -> Option<OwnMotion> {
        let order = snapshot.own_order()?;
        if self.last.is_some_and(|last| order <= last) {
            return None;
        }
        self.last = Some(order);
        let own = snapshot.own?;
        match &self.base {
            // the inventory of the server did not change since the one the client holds
            Some(base) if own.inventory_seq <= base.seq => {
                self.base_holds_through = self.base_holds_through.max(own.applied_seq());
            }
            _ => {
                let held = self.coming.entry(own.inventory_seq).or_default();
                *held = (*held).max(own.applied_seq());
            }
        }
        self.stale = true;
        Some(own)
    }

    /// Takes `inventory`, the inventory of the server after the input `inventory.seq`, and
    /// after the inputs the states taken since said it held through.
    fn receive(&mut self, inventory: OwnInventory) {
        let later = match inventory.seq.checked_add(1) {
            Some(next) => self.coming.split_off(&next),
            None => BTreeMap::new(),
        };
        let held = std::mem::replace(&mut self.coming, later);
        self.base_holds_through = held.into_values().fold(inventory.seq, u32::max);
        self.base = Some(inventory);
        self.stale = true;
    }

    /// The first input the client still needs once the server acknowledged `acknowledged`: the
    /// moves are replayed from it, the inventory actions after `base_holds_through`.
    fn first_needed(&self, acknowledged: u32) -> u32 {
        match self.base {
            Some(_) => acknowledged.min(self.base_holds_through.saturating_add(1)),
            None => acknowledged,
        }
    }
}

/// Forgets what the last session's server sent of the players.
pub fn forget_player_news(mut news: ResMut<PlayerNews>, mut sync: ResMut<OwnSync>) {
    *news = PlayerNews::default();
    *sync = OwnSync::default();
}

/// Applies what the server sent of the players: the other players take their motions, and are
/// drawn between them (`interpolation::interpolate_remote_players`), and their views once they
/// are spawned; the local player's prediction is checked against its state and corrected if
/// they differ, and its inventory predicted from the server's with the actions it has not
/// applied yet.
#[allow(clippy::type_complexity)]
pub fn update_players_system(
    mut players: Query<(
        &mut Player,
        &mut Transform,
        Option<&mut HeldItem>,
        Option<&mut Worn>,
        Option<&mut WornAccessories>,
        Option<&mut OffHandItem>,
        Option<&mut RemoteMotion>,
        Option<&mut VisualErrorOffset>,
    )>,
    mut sim_clock: Option<ResMut<super::sim_clock::SimClock>>,
    (mut news, mut sync): (ResMut<PlayerNews>, ResMut<OwnSync>),
    mut unacknowledged_inputs: ResMut<UnacknowledgedInputs>,
    mut tick_buffer: ResMut<PlayerTickInputsBuffer>,
    client: Res<TargetServer>,
    mut world_map: ResMut<ClientWorldMap>,
    mut inventory: ResMut<Inventory>,
    mut block_changes: MessageWriter<BlockChanged>,
    mut ledger: Option<ResMut<crate::world::prediction::BlockPredictionLedger>>,
    mut camera: Query<(&mut CameraController, &mut Transform), (With<Camera>, Without<Player>)>,
    mut gravity_turn: Option<ResMut<crate::camera::GravityTurn>>,
) {
    // No update can concern us before the server gave us our id
    let Some(my_id) = client.session_token else {
        return;
    };
    let news = news.as_mut();
    let sync = sync.as_mut();

    // What everyone sees of each player, once it is spawned
    news.views.retain(|&id, view| {
        let Some((mut player, _, held, worn, passives, off_hand, ..)) =
            players.iter_mut().find(|(player, ..)| player.id == id)
        else {
            return true;
        };
        player.health = view.health;
        player.game_mode = view.game_mode;
        player.death_cause = view.death_cause;
        if id != my_id {
            if let Some(mut held) = held {
                held.set_if_neq(HeldItem(view.held));
            }
            if let Some(mut worn) = worn {
                worn.set_if_neq(Worn {
                    armour: view.worn,
                    wings: view.wings,
                    cape: view.cape,
                });
            }
            if let Some(mut passives) = passives {
                passives.set_if_neq(WornAccessories(view.passives));
            }
            if let Some(mut off_hand) = off_hand {
                off_hand.set_if_neq(OffHandItem(view.off_hand));
            }
        }
        false
    });

    let own_spawned = players.iter().any(|(player, ..)| player.id == my_id);
    if own_spawned {
        if let Some(vitals) = news.vitals.take() {
            if let Some((mut player, ..)) = players.iter_mut().find(|(p, ..)| p.id == my_id) {
                player.air = vitals.air;
                player.bottle = vitals.bottle;
                player.food = vitals.food;
                player.experience = vitals.experience;
                player.burning_ticks = vitals.burning_ticks;
                player.effects = vitals.effects;
            }
        }
        if let Some(own_inventory) = news.inventory.take() {
            sync.receive(own_inventory);
        }
    }

    for snapshot in news.snapshots.drain(..) {
        for motion in &snapshot.others {
            if motion.id == my_id {
                continue;
            }
            let Some((mut player, mut transform, .., remote, _)) = players
                .iter_mut()
                .find(|(player, ..)| player.id == motion.id)
            else {
                continue;
            };
            let orientation = motion.orientation.rotation();
            // `Player::position` and its orientation are the server's latest, for the game; the
            // body drawn follows a little behind, between the states of the ticks around, and
            // its pose is that of the time drawn (`interpolate_remote_players`)
            match remote {
                Some(mut remote) => {
                    let taken = remote.push(Snapshot {
                        tick: snapshot.tick,
                        position: motion.position,
                        orientation,
                        epoch: motion.teleport_epoch,
                        pose: motion.pose,
                    });
                    // one that came late, after a later one, is dropped whole
                    if !taken {
                        continue;
                    }
                    player.position = motion.position;
                    player.teleport_epoch = motion.teleport_epoch;
                }
                None => {
                    transform.translation = motion.position;
                    player.set_movement_state(motion.movement());
                    motion.pose.apply(&mut player);
                }
            }
            player.camera_transform.rotation = orientation;
        }

        if !own_spawned {
            continue;
        }
        let Some(own) = sync.take(&snapshot) else {
            continue;
        };
        // The fixed clock follows how many of its inputs wait on the server, and catches up at
        // once with those it made up, come late
        if let Some(clock) = sim_clock.as_deref_mut() {
            clock.nudge(own.input_buffer_margin);
            clock.catch_up(own.last_ack_seq, own.inputs_made_up, tick_buffer.last_seq);
        }
        // the inputs sent after one whose stamp the server refused are predicted again
        let refused = tick_buffer.note_ack(
            own.last_ack_seq,
            own.last_ack_tick,
            &unacknowledged_inputs.0,
        );
        let sim_offset = tick_buffer.sim_offset();
        let Some((mut player, mut transform, .., error)) =
            players.iter_mut().find(|(player, ..)| player.id == my_id)
        else {
            continue;
        };
        player.parries = own.parries;
        align_place_wait(&mut player, &own, &mut unacknowledged_inputs.0);
        let before = (player.position, player.teleport_epoch);
        let afoot = player.deck.is_none();
        // A ghost block the moves were predicted on (or in) was settled away since the last
        // state, or the server takes the inputs in flight at other ticks: they are replayed on
        // the world as it is (`world::prediction`)
        let settled = ledger
            .as_deref_mut()
            .is_some_and(|ledger| ledger.take_reconcile())
            || refused;
        let laid = reconcile_prediction(
            &mut player,
            &own,
            (sync.first_needed(own.last_ack_seq), sim_offset),
            (&mut unacknowledged_inputs.0, &mut tick_buffer.buffer),
            &mut world_map.blocks,
            settled,
        );
        // The server made up inputs the client had not numbered yet, its frames late
        // (`OwnMotion::inputs_made_up`): their moves are in the state just taken, and the next
        // input follows them rather than playing them again, a step ahead of the server
        tick_buffer.last_seq = tick_buffer.last_seq.max(own.last_ack_seq);
        player.sky_anchor = own.movement.sky_anchor;
        // A correction that takes the player into another frame of the solar system, or back,
        // takes its view along, as the crossing it predicted or not would have
        if afoot && player.deck.is_none() && before.1 == player.teleport_epoch {
            let time = tick_buffer.sim_tick(tick_buffer.last_seq).unwrap_or(0) as f64;
            let clock = world_map.blocks.planet_clock();
            let crossing = world_map.blocks.solar().and_then(|solar| {
                let (time, running) = (clock.at(time), clock.is_running());
                solar.crossing_between(before.0, player.position, time, running)
            });
            if let (Some(crossing), Some(turn)) = (crossing, gravity_turn.as_deref_mut()) {
                for (mut controller, mut camera) in &mut camera {
                    turn.cross(&crossing, player.gravity, &mut controller, &mut camera);
                }
            }
        }
        // A correction is drawn away smoothly, from where the player was drawn
        if let Some(mut offset) = error {
            offset.absorb(before, (player.position, player.teleport_epoch));
        }
        block_changes.write_batch(laid.into_iter().map(|position| BlockChanged {
            position,
            before: None,
            after: world_map.blocks.get_block(position).copied(),
            by_local_player: true,
        }));
        transform.translation = player.position;
    }

    // The inventory and the open chest or furnace resume from the server's, with the actions
    // it has not applied yet
    if !sync.stale {
        return;
    }
    let (Some(base), Some((mut player, ..))) = (
        &sync.base,
        players.iter_mut().find(|(player, ..)| player.id == my_id),
    ) else {
        return;
    };
    sync.stale = false;
    player.inventory = base.inventory.clone();
    if let (Some(chest), Some(contents)) = (base.inventory.open_chest, &base.open_chest) {
        world_map
            .blocks
            .insert_container(chest, (**contents).clone());
        // and the other half of a large chest
        let halves = shared::world::large_chest(&world_map.blocks, chest);
        if let (Some((first, second)), Some(half)) = (halves, &base.open_chest_half) {
            let other = if first == chest { second } else { first };
            world_map.blocks.insert_container(other, (**half).clone());
        }
    }
    // The chest on the back of a donkey comes the same way
    if let (Some(pack), Some(contents)) = (base.inventory.open_pack, &base.open_chest) {
        world_map.blocks.packs.clear();
        world_map.blocks.packs.insert(pack, (**contents).clone());
    }
    if let (Some(pos), Some(furnace)) = (base.inventory.open_furnace, &base.open_furnace) {
        world_map.blocks.insert_furnace(pos, (**furnace).clone());
    }
    let not_applied = unacknowledged_inputs
        .0
        .iter()
        .chain(tick_buffer.buffer.iter())
        .filter(|input| input.seq > sync.base_holds_through);
    for input in not_applied {
        // what its clicks used up (a block placed, a food eaten), which came before its
        // inventory actions in the frame (`interactions::handle_block_interactions`)
        for consumption in &input.consumed {
            consumption.replay(&mut player.inventory);
        }
        simulate_inventory_actions(
            &mut player,
            &mut world_map.blocks,
            input,
            CallerType::Client,
        );
    }
    // only a real change marks the inventory changed: it is predicted again at each state of
    // the server, and the screens that show it (the shop of a mod) rebuild on each change
    if *inventory != player.inventory {
        inventory.clone_from(&player.inventory);
    }
}

/// Compares what the client predicted after the input `own` acknowledges (by its number,
/// `PlayerFrameInput::seq`, never by its time, which a clock may set back) with what the server
/// computed. When they differ by more than the float noise of two machines
/// (`MovementState::approx_eq`), the prediction resumes from the server's state: every input
/// the server has not simulated yet is replayed on top of it, after the slabs of an open ether
/// bridge it lays (`ether::lay_bridge`), as live, each at the tick the server takes it at by
/// `sim_offset` (`expected_tick`); and so they are when `settled`, a block predicted where the
/// player moved having been taken back since. The inputs before `keep_from`, or before the
/// acknowledged one, are forgotten. Returns the slabs it laid anew.
fn reconcile_prediction(
    player: &mut Player,
    own: &OwnMotion,
    (keep_from, sim_offset): (u32, Option<i64>),
    (unacknowledged_inputs, not_uploaded_inputs): (
        &mut Vec<PlayerFrameInput>,
        &mut [PlayerFrameInput],
    ),
    blocks: &mut ChunkMap,
    settled: bool,
) -> Vec<IVec3> {
    let acknowledged = own.last_ack_seq;
    let predicted = unacknowledged_inputs
        .iter()
        .find(|input| input.seq == acknowledged)
        .map(|input| input.predicted);

    if predicted.is_none() && !unacknowledged_inputs.is_empty() && acknowledged != 0 {
        // The server acknowledged an input we do not know: forget the inputs it cannot
        // have taken into account.
        warn!(
            "No matching input for the last input acknowledged {acknowledged}, resyncing on the server state. Unacknowledged inputs: {:?}",
            unacknowledged_inputs
                .iter()
                .map(|input| input.seq)
                .collect::<Vec<_>>()
        );
        // but those whose inventory actions it has yet to play, when it made up their ticks
        if keep_from == acknowledged {
            unacknowledged_inputs.clear();
        }
    }
    unacknowledged_inputs.retain(|input| input.seq >= acknowledged.min(keep_from));

    if !settled && predicted.is_some_and(|predicted| predicted.approx_eq(&own.movement)) {
        return Vec::new();
    }
    // A passenger is carried by the server, which no prediction foresees, nor that the server
    // lies the player down in a bed or wakes it
    let carried = own
        .movement
        .riding
        .is_some_and(|riding| riding.is_carried())
        || predicted.is_some_and(|predicted| {
            predicted.sleeping.is_some() != own.movement.sleeping.is_some()
        });
    // a replay of a block settled away is no mismatch
    let mismatch = predicted.filter(|predicted| !carried && !predicted.approx_eq(&own.movement));
    if let Some(predicted) = mismatch {
        warn!(
            "Player position mismatch: Client({predicted:?}) != Server({:?}) at input {acknowledged} (id={})",
            own.movement, player.id
        );
    }

    // Replay the inputs the server has not simulated yet, those not uploaded yet included, and
    // record what each of them now predicts, which later updates are checked against. Only
    // the movement is replayed: the blocks are not rolled back.
    player.set_movement_state(own.movement);
    let remaining_inputs = unacknowledged_inputs
        .iter_mut()
        .chain(not_uploaded_inputs.iter_mut())
        .filter(|input| input.seq >= acknowledged);
    let mut laid = Vec::new();
    for input in remaining_inputs {
        // The acknowledged input is only given the state the server sent
        if input.seq > acknowledged {
            laid.extend(lay_bridge(player, blocks, input));
            // the stamp it went with stays, which the server judges
            let stamp = input.sim_tick;
            input.sim_tick = expected_tick(sim_offset, input);
            simulate_player_movement(player, blocks, input);
            input.sim_tick = stamp;
        }
        input.predicted = player.movement_state();
    }
    laid
}

/// Keeps the cadence of the blocks the player places on the server's
/// (`OwnMotion::place_wait_ms`): the clicks of a frame are predicted once, after its steps,
/// which the server simulates one by one, so a held button places a little later or earlier on
/// the client. The wait the client predicted after the acknowledged input (the last of its
/// frame, `PlayerFrameInput::predicted_place_wait`) is moved to the server's, and the wait of
/// the player by as much: the next block it predicts is the one the server places. A wait that
/// only a release ends, or none (the button up), is left as it is.
fn align_place_wait(player: &mut Player, own: &OwnMotion, inputs: &mut [PlayerFrameInput]) {
    let server = shared::messages::place_wait_from_wire(own.place_wait_ms);
    let Some(input) = inputs
        .iter_mut()
        .find(|input| input.seq == own.last_ack_seq)
    else {
        return;
    };
    let Some(predicted) = input.predicted_place_wait else {
        return;
    };
    if predicted == server
        || predicted == u64::MAX
        || server == u64::MAX
        || player.place_wait_ms == 0
        || player.place_wait_ms == u64::MAX
    {
        return;
    }
    player.place_wait_ms = if server > predicted {
        player.place_wait_ms.saturating_add(server - predicted)
    } else {
        player.place_wait_ms.saturating_sub(predicted - server)
    };
    // once only, whatever state acknowledges the input again
    input.predicted_place_wait = Some(server);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::data::GameAction;
    use crate::network::buffered_client::{CurrentFrameInputs, SyncTime};
    use crate::network::upload_player_inputs_system;
    use crate::player::{
        local_player_is_simulated, player_movement_system, pre_input_update_system,
        LocalPlayerMoved,
    };
    use crate::state::KeyMap;
    use crate::ui::hud::UIMode;
    use bevy_renet::RenetClient;

    /// A player the server says left goes with its label; the local player and the others
    /// stay, even if the server named the local one.
    #[test]
    fn a_player_who_left_is_taken_out_with_its_label() {
        let mut world = World::new();
        let player = |id| Player { id, ..default() };
        let me = world.spawn((player(1), CurrentPlayerMarker {})).id();
        let leaver = world.spawn(player(2)).id();
        let other = world.spawn(player(3)).id();
        let label = |entity| PlayerLabel {
            entity,
            name: String::new(),
        };
        let leaver_label = world.spawn(label(leaver)).id();
        let other_label = world.spawn(label(other)).id();

        remove_player(&mut world, 2);
        remove_player(&mut world, 1);

        for gone in [leaver, leaver_label] {
            assert!(world.get_entity(gone).is_err());
        }
        for kept in [me, other, other_label] {
            assert!(world.get_entity(kept).is_ok());
        }
    }

    /// A label waits hidden until `player_labels_system` places it: unplaced, it would show in
    /// the top-left corner, as the local player's name did while the world loaded.
    #[test]
    fn a_new_label_is_hidden_until_placed() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::text::Font>();
        let player = app.world_mut().spawn_empty().id();
        app.add_systems(
            Update,
            move |mut commands: Commands, assets: Res<AssetServer>| {
                spawn_player_label(&mut commands, &assets, player, "me");
            },
        );
        app.update();

        let world = app.world_mut();
        let mut labels = world.query::<(&PlayerLabel, &Visibility)>();
        let (label, shown) = labels.single(world).unwrap();
        assert_eq!(label.entity, player);
        assert_eq!(*shown, Visibility::Hidden);
    }
    use shared::messages::{NetworkAction, PlayerFrameInput};
    use shared::players::game_mode::GameMode;
    use shared::players::{blocks::CallerType, simulation::simulate_player_actions, MovementState};
    use shared::world::{BlockId, ChunkMap};
    use std::collections::{BTreeMap, VecDeque};

    const PLAYER_ID: u64 = 1;

    /// All the server said of a player at one of its ticks, as the tests build it: `deliver`
    /// hands it to the client as the messages that carry it (`PlayerSnapshot`,
    /// `PlayerStateView`, `OwnInventory`, `OwnVitals`).
    #[derive(Clone)]
    struct PlayerUpdateEvent {
        id: PlayerId,
        movement: MovementState,
        orientation: Quat,
        tick: u64,
        last_ack_time: u64,
        last_ack_seq: u32,
        inventory: Option<Inventory>,
        open_chest: Option<Box<shared::world::Container>>,
        open_chest_half: Option<Box<shared::world::Container>>,
        open_furnace: Option<Box<shared::world::Furnace>>,
        health: u32,
        air: u16,
        food: u8,
        experience: shared::players::experience::Experience,
        burning_ticks: u16,
        game_mode: GameMode,
        death_cause: Option<shared::players::game_mode::DeathCause>,
        swinging: bool,
        eat_ms: u32,
        held: Option<shared::players::Held>,
        worn: shared::players::armour::WornArmour,
        passives: shared::players::accessories::WornPassives,
        wings: Option<shared::players::wings::WingKind>,
        cape: bool,
        off_hand: Option<shared::players::Held>,
        effects: shared::players::effects::StatusEffects,
        parries: u8,
        hand_uses: shared::players::hands::HandUses,
    }

    impl PlayerUpdateEvent {
        /// The state of the local player it carries, with an inventory after its last input.
        fn own(&self) -> OwnMotion {
            OwnMotion {
                last_ack_seq: self.last_ack_seq,
                last_ack_time: self.last_ack_time,
                last_ack_tick: 0,
                inventory_seq: self.last_ack_seq,
                movement: self.movement,
                orientation: self.orientation,
                parries: self.parries,
                inputs_made_up: 0,
                input_buffer_margin: 0,
                place_wait_ms: 0,
            }
        }
    }

    /// Hands `update` to the client as the server sends it: the view of the player, and for the
    /// local player its vitals and its inventory (when the update carries one), then the
    /// snapshot.
    fn deliver(app: &mut App, update: PlayerUpdateEvent) {
        let mut news = app.world_mut().resource_mut::<PlayerNews>();
        news.views.insert(
            update.id,
            PlayerStateView {
                id: update.id,
                health: update.health,
                game_mode: update.game_mode,
                death_cause: update.death_cause,
                held: update.held,
                worn: update.worn,
                passives: update.passives,
                wings: update.wings,
                cape: update.cape,
                off_hand: update.off_hand,
            },
        );
        if update.id != PLAYER_ID {
            // as the server sends the others: their motion, of the state the server holds
            let mut other = Player::new(
                update.id,
                String::new(),
                update.movement.position,
                Transform::default(),
            );
            other.set_movement_state(update.movement);
            other.camera_transform.rotation = update.orientation;
            other.is_swinging = update.swinging;
            other.eat_ms = update.eat_ms;
            other.parries = update.parries;
            other.hand_uses = update.hand_uses;
            news.snapshot(PlayerSnapshot {
                tick: update.tick,
                own: None,
                others: vec![shared::messages::PlayerMotion::of(&other)],
            });
            return;
        }
        news.vitals = Some(OwnVitals {
            air: update.air,
            bottle: shared::players::air::MAX_BOTTLE,
            food: update.food,
            experience: update.experience,
            burning_ticks: update.burning_ticks,
            effects: update.effects.clone(),
        });
        if let Some(inventory) = &update.inventory {
            news.inventory = Some(OwnInventory {
                seq: update.last_ack_seq,
                inventory: inventory.clone(),
                open_chest: update.open_chest.clone(),
                open_chest_half: update.open_chest_half.clone(),
                open_furnace: update.open_furnace.clone(),
            });
        }
        news.snapshot(PlayerSnapshot {
            tick: update.tick,
            own: Some(update.own()),
            others: Vec::new(),
        });
    }

    fn input(time_ms: u64) -> PlayerFrameInput {
        PlayerFrameInput {
            seq: time_ms as u32,
            time_ms,
            ..default()
        }
    }

    fn app_with_player() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<PlayerNews>()
            .init_resource::<OwnSync>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<PlayerTickInputsBuffer>()
            .insert_resource(Inventory::new())
            .insert_resource(UnacknowledgedInputs(vec![input(10), input(20)]))
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: Some(PLAYER_ID),
                state: TargetServerState::FullyReady,
                connect_token: None,
            })
            .add_message::<crate::world::BlockChanged>()
            .add_systems(Update, update_players_system);
        let player = app
            .world_mut()
            .spawn((
                Player::new(PLAYER_ID, "me".into(), Vec3::ZERO, Transform::default()),
                Transform::default(),
            ))
            .id();
        (app, player)
    }

    #[test]
    fn another_player_holds_the_items_the_server_says_in_both_hands() {
        let (mut app, _) = app_with_player();
        let other = app
            .world_mut()
            .spawn((
                Player::new(
                    PLAYER_ID + 1,
                    "other".into(),
                    Vec3::ZERO,
                    Transform::default(),
                ),
                Transform::default(),
                HeldItem::default(),
                OffHandItem::default(),
            ))
            .id();
        let pickaxe = shared::players::Held {
            item: shared::world::ItemId::WoodenPickaxe,
            enchanted: true,
        };
        let torch = shared::players::Held {
            item: shared::world::ItemId::Torch,
            enchanted: false,
        };
        for held in [Some(pickaxe), None] {
            deliver(
                &mut app,
                PlayerUpdateEvent {
                    id: PLAYER_ID + 1,
                    tick: 0,
                    movement: MovementState::default(),
                    orientation: Quat::IDENTITY,
                    last_ack_time: 0,
                    last_ack_seq: 0,
                    inventory: None,
                    open_chest: None,
                    open_furnace: None,
                    open_chest_half: None,
                    health: shared::players::game_mode::MAX_HEALTH,
                    air: shared::players::air::MAX_AIR,
                    food: shared::players::hunger::MAX_FOOD,
                    experience: Default::default(),
                    burning_ticks: 0,
                    game_mode: Default::default(),
                    death_cause: None,
                    swinging: false,
                    eat_ms: 0,
                    held,
                    worn: Default::default(),
                    passives: Default::default(),
                    wings: None,
                    cape: false,
                    off_hand: held.map(|_| torch),
                    effects: Default::default(),
                    parries: 0,
                    hand_uses: Default::default(),
                },
            );
            app.update();
            assert_eq!(app.world().get::<HeldItem>(other), Some(&HeldItem(held)));
            assert_eq!(
                app.world().get::<OffHandItem>(other),
                Some(&OffHandItem(held.map(|_| torch)))
            );
        }
    }

    /// The server refused the stamp of an input, its queue having stood still meanwhile, and
    /// takes it and those sent after it at its own ticks, where a wall pushes the player: the
    /// client replays them there, though it predicted the acknowledged one right, so that each
    /// of the next ones is not corrected in turn (`server/tests/movers.rs`).
    #[test]
    fn the_inputs_after_a_refused_stamp_are_replayed_at_the_server_ticks() {
        use shared::world::{Mover, MoverCell, MoverKey};
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(63));
        blocks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(32, 3, 32),
            BlockId::Stone,
        );
        // a wall two high that glides south (+z) at 10 blocks a second, its north face reaching
        // the player's box at about tick 116
        let cells = (-8..=8)
            .flat_map(|x| (4..=5).map(move |y| (x, y)))
            .map(|(x, y)| MoverCell {
                at: IVec3::new(x, y, 0),
                block: BlockId::Stone,
            })
            .collect();
        let key = |tick: u64, z: f32| MoverKey {
            tick,
            origin: Vec3::new(0.0, 0.0, z),
        };
        blocks
            .movers_mut()
            .set(Mover::new(1, cells, vec![key(100, -3.5), key(178, 9.5)]));
        let mut client = Player::new(PLAYER_ID, "me".into(), Vec3::new(0.5, 4.9, 0.5), default());
        client.on_ground = true;
        let mut server = client.clone();

        // The client stamped six inputs standing still at ticks 101 to 106, before the wall came
        let mut sent: Vec<_> = (1..=6)
            .map(|seq| PlayerFrameInput {
                seq,
                delta_ms: shared::fixed_step_ms(u64::from(seq)),
                sim_tick: Some(100 + u64::from(seq)),
                ..default()
            })
            .collect();
        for input in &mut sent {
            simulate_player_movement(&mut client, &blocks, input);
            input.predicted = client.movement_state();
        }
        // The server took them 12 ticks later, out of its window: at its own ticks
        let late = shared::world::movers::MAX_SIM_TICK_DRIFT + 6;
        let mut states = Vec::new();
        for input in &sent {
            let taken = PlayerFrameInput {
                sim_tick: input.sim_tick.map(|tick| tick + late),
                ..input.clone()
            };
            simulate_player_movement(&mut server, &blocks, &taken);
            states.push(server.movement_state());
        }
        assert_eq!(sent[0].predicted, states[0], "the wall had not come yet");
        assert!(
            !sent[5].predicted.approx_eq(&states[5]),
            "the wall pushed the player on the server only"
        );

        // The state after the first comes back, at the server's tick
        let mut buffer = crate::network::buffered_client::PlayerTickInputsBuffer::default();
        let refused = buffer.note_ack(1, 101 + late, &sent);
        assert!(refused);
        let own = OwnMotion {
            last_ack_seq: 1,
            last_ack_time: 0,
            last_ack_tick: 101 + late,
            inventory_seq: 1,
            movement: states[0],
            orientation: Quat::IDENTITY,
            parries: 0,
            inputs_made_up: 0,
            input_buffer_margin: 0,
            place_wait_ms: 0,
        };
        reconcile_prediction(
            &mut client,
            &own,
            (u32::MAX, buffer.sim_offset()),
            (&mut sent, &mut []),
            &mut blocks,
            refused,
        );
        for (input, state) in sent.iter().zip(&states).skip(1) {
            assert!(
                input.predicted.approx_eq(state),
                "input {} predicted at the stamp it went with",
                input.seq
            );
            assert_eq!(
                input.sim_tick,
                Some(100 + u64::from(input.seq)),
                "re-stamped"
            );
        }
    }

    #[test]
    fn a_knock_back_by_the_server_sticks_through_the_reconciliation() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(63));
        blocks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(32, 3, 32),
            BlockId::Stone,
        );
        let mut client = Player::new(PLAYER_ID, "me".into(), Vec3::new(0.5, 4.9, 0.5), default());
        client.on_ground = true;
        let mut server = client.clone();
        let start = client.position;
        let frame = |time_ms: u64| PlayerFrameInput {
            seq: time_ms as u32,
            time_ms,
            delta_ms: 50,
            ..default()
        };

        // The client predicted three inputs standing still
        let mut sent: Vec<_> = [10, 20, 30].map(frame).into();
        for input in &mut sent {
            simulate_player_movement(&mut client, &blocks, input);
            input.predicted = client.movement_state();
        }
        // The server simulated the first, then a mob knocked the player back
        simulate_player_movement(&mut server, &blocks, &sent[0]);
        server.knock_back(Vec3::X, 6.0);
        let update = |server: &Player, last_ack_time: u64| PlayerUpdateEvent {
            id: PLAYER_ID,
            tick: 0,
            movement: server.movement_state(),
            orientation: Quat::IDENTITY,
            last_ack_time,
            last_ack_seq: last_ack_time as u32,
            inventory: None,
            open_chest: None,
            open_furnace: None,
            open_chest_half: None,
            health: server.health,
            air: server.air,
            food: server.food,
            experience: Default::default(),
            burning_ticks: server.burning_ticks,
            game_mode: server.game_mode,
            death_cause: None,
            swinging: false,
            eat_ms: 0,
            held: None,
            worn: Default::default(),
            passives: Default::default(),
            wings: None,
            cape: false,
            off_hand: None,
            effects: Default::default(),
            parries: 0,
            hand_uses: Default::default(),
        };
        reconcile_prediction(
            &mut client,
            &update(&server, 10).own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );

        // The client resumed from the push and replayed its two other inputs on it
        for input in &sent[1..] {
            simulate_player_movement(&mut server, &blocks, input);
        }
        assert_eq!(client.movement_state(), server.movement_state());
        assert!(client.position.x > start.x + 0.2, "at {}", client.position);

        // The next update agrees with what the client now predicts: nothing is corrected
        let mut expected = server.clone();
        let mut server = Player::new(PLAYER_ID, "me".into(), start, default());
        server.on_ground = true;
        simulate_player_movement(&mut server, &blocks, &frame(10));
        server.knock_back(Vec3::X, 6.0);
        simulate_player_movement(&mut server, &blocks, &frame(20));
        client.position.y += 100.0;
        reconcile_prediction(
            &mut client,
            &update(&server, 20).own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );
        assert_eq!(
            client.position.y,
            expected.position.y + 100.0,
            "not resynced"
        );
        expected.position.y += 100.0;
        assert_eq!(client.movement_state(), expected.movement_state());
    }

    #[test]
    fn a_drag_by_the_server_carries_through_the_reconciliation_and_ends_alike() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(63));
        blocks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(32, 3, 32),
            BlockId::Stone,
        );
        blocks.fill_box(
            IVec3::new(-32, 4, -32),
            IVec3::new(32, 30, 32),
            BlockId::Water,
        );
        let mut client = Player::new(PLAYER_ID, "me".into(), Vec3::new(0.5, 20.0, 0.5), default());
        client.on_ground = false;
        let mut server = client.clone();
        // The player holds jump all along, to swim up
        let frame = |time_ms: u64| PlayerFrameInput {
            seq: time_ms as u32,
            time_ms,
            delta_ms: 50,
            inputs: [NetworkAction::JumpOrFlyUp].into(),
            ..default()
        };
        let mut sent: Vec<_> = (1..=60).map(|i| frame(i * 10)).collect();
        for input in &mut sent {
            simulate_player_movement(&mut client, &blocks, input);
            input.predicted = client.movement_state();
        }
        // The server simulated the first, then a Drowner grabbed the player
        simulate_player_movement(&mut server, &blocks, &sent[0]);
        server.drag();
        let grabbed_at = server.position.y;
        let update = PlayerUpdateEvent {
            id: PLAYER_ID,
            tick: 0,
            movement: server.movement_state(),
            orientation: Quat::IDENTITY,
            last_ack_time: 10,
            last_ack_seq: 10,
            inventory: None,
            open_chest: None,
            open_furnace: None,
            open_chest_half: None,
            health: server.health,
            air: server.air,
            food: server.food,
            experience: Default::default(),
            burning_ticks: server.burning_ticks,
            game_mode: server.game_mode,
            death_cause: None,
            swinging: false,
            eat_ms: 0,
            held: None,
            worn: Default::default(),
            passives: Default::default(),
            wings: None,
            cape: false,
            off_hand: None,
            effects: Default::default(),
            parries: 0,
            hand_uses: Default::default(),
        };
        reconcile_prediction(
            &mut client,
            &update.own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );

        // The client replayed the drag: it sinks for 40 inputs of 50 ms, then swims up, as the
        // server does
        let mut lowest = server.position.y;
        for input in &sent[1..] {
            simulate_player_movement(&mut server, &blocks, input);
            assert_eq!(
                input.predicted,
                server.movement_state(),
                "at {}",
                input.time_ms
            );
            lowest = lowest.min(server.position.y);
        }
        assert_eq!(client.movement_state(), server.movement_state());
        assert_eq!(client.dragged_ms, 0);
        assert!(
            (grabbed_at - lowest - 2.0).abs() < 0.01,
            "sank from {grabbed_at} to {lowest}"
        );
        assert!(
            client.position.y > lowest + 1.0,
            "rose to {}",
            client.position.y
        );
    }

    #[test]
    fn a_hungry_player_told_by_the_server_stops_sprinting_in_the_replayed_prediction() {
        let (mut app, player) = app_with_player();
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(63));
        blocks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(32, 3, 32),
            BlockId::Stone,
        );
        let mut server = Player::new(PLAYER_ID, "me".into(), Vec3::new(0.5, 4.9, 0.5), default());
        server.on_ground = true;
        let sprint = |time_ms: u64| PlayerFrameInput {
            seq: time_ms as u32,
            time_ms,
            delta_ms: 50,
            inputs: [NetworkAction::MoveForward, NetworkAction::Sprint].into(),
            ..default()
        };
        // The server ran the first sprint, then the player got hungry
        simulate_player_movement(&mut server, &blocks, &sprint(10));
        assert!(server.is_sprinting);
        app.world_mut().resource_mut::<ClientWorldMap>().blocks = blocks;
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0 =
            vec![sprint(10), sprint(20), sprint(30)];
        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: server.movement_state(),
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: None,
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: server.health,
                air: server.air,
                food: 6,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: GameMode::Survival,
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        let client = app.world().get::<Player>(player).unwrap();
        assert_eq!(client.food, 6);
        assert!(!client.is_sprinting, "the replay sprinted on");
    }

    /// The state the server sends for the input `seq`, which it says it simulated at
    /// `time_ms`.
    fn acknowledging(server: &Player, seq: u32, time_ms: u64) -> PlayerUpdateEvent {
        PlayerUpdateEvent {
            id: PLAYER_ID,
            tick: 0,
            movement: server.movement_state(),
            orientation: Quat::IDENTITY,
            last_ack_time: time_ms,
            last_ack_seq: seq,
            inventory: None,
            open_chest: None,
            open_furnace: None,
            open_chest_half: None,
            health: server.health,
            air: server.air,
            food: server.food,
            experience: Default::default(),
            burning_ticks: server.burning_ticks,
            game_mode: server.game_mode,
            death_cause: None,
            swinging: false,
            eat_ms: 0,
            held: None,
            worn: Default::default(),
            passives: Default::default(),
            wings: None,
            cape: false,
            off_hand: None,
            effects: Default::default(),
            parries: 0,
            hand_uses: Default::default(),
        }
    }

    /// The inputs are acknowledged by their numbers: a clock set back between two of them, which
    /// gives the later one an earlier time, neither keeps an input the server simulated nor
    /// replays it again.
    #[test]
    fn the_inputs_are_acknowledged_by_number_whatever_their_clock_says() {
        let mut blocks = flat_world();
        let spawn = Vec3::new(0.5, 64.9, 0.5);
        let mut client = Player::new(PLAYER_ID, "me".into(), spawn, default());
        client.on_ground = true;
        let mut server = client.clone();
        let walk = |seq: u32, time_ms: u64| PlayerFrameInput {
            seq,
            time_ms,
            delta_ms: 50,
            inputs: [NetworkAction::MoveForward].into(),
            ..default()
        };
        // The clock went 10 s back between the second input and the third
        let mut sent = vec![
            walk(1, 20_000),
            walk(2, 20_050),
            walk(3, 10_000),
            walk(4, 10_050),
        ];
        for input in &mut sent {
            simulate_player_movement(&mut client, &blocks, input);
            input.predicted = client.movement_state();
        }
        let predicted = client.movement_state();
        for input in &sent[..3] {
            simulate_player_movement(&mut server, &blocks, input);
        }
        reconcile_prediction(
            &mut client,
            &acknowledging(&server, 3, 10_000).own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );
        assert_eq!(
            sent.iter().map(|input| input.seq).collect::<Vec<_>>(),
            [3, 4]
        );
        assert_eq!(client.movement_state(), predicted, "nothing corrected");

        // The server pushed the player meanwhile: the last input is replayed once on its state
        server.knock_back(Vec3::X, 6.0);
        let mut expected = server.clone();
        simulate_player_movement(&mut expected, &blocks, &sent[1]);
        reconcile_prediction(
            &mut client,
            &acknowledging(&server, 3, 10_000).own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );
        assert_eq!(client.movement_state(), expected.movement_state());
    }

    /// The server and the client compute the same move apart from float noise: a state within
    /// a millimetre of the prediction leaves it as it is, one farther is taken.
    #[test]
    fn a_server_within_a_millimetre_of_the_prediction_corrects_nothing() {
        let mut blocks = flat_world();
        let spawn = Vec3::new(0.5, 64.9, 0.5);
        let mut client = Player::new(PLAYER_ID, "me".into(), spawn, default());
        client.on_ground = true;
        let mut sent = vec![PlayerFrameInput {
            seq: 1,
            time_ms: 10,
            delta_ms: 50,
            ..default()
        }];
        simulate_player_movement(&mut client, &blocks, &sent[0]);
        sent[0].predicted = client.movement_state();
        let predicted = client.movement_state();
        let mut server = client.clone();

        server.position.x += 4e-4;
        let update = acknowledging(&server, 1, 10);
        reconcile_prediction(
            &mut client,
            &update.own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );
        assert_eq!(client.movement_state(), predicted);

        server.position.x += 2e-3;
        let update = acknowledging(&server, 1, 10);
        reconcile_prediction(
            &mut client,
            &update.own(),
            (u32::MAX, None),
            (&mut sent, &mut []),
            &mut blocks,
            false,
        );
        assert_eq!(client.position, server.position);
    }

    /// A correction takes the simulated player to the server's state at once, and the body
    /// drawn from where it was (`VisualErrorOffset`).
    #[test]
    fn a_correction_is_drawn_from_where_the_player_was() {
        let (mut app, player) = app_with_player();
        app.world_mut()
            .entity_mut(player)
            .insert((CurrentPlayerMarker {}, VisualErrorOffset::default()));
        let mut server = Player::new(PLAYER_ID, "me".into(), Vec3::ZERO, Transform::default());
        server.position.x = 0.25;
        deliver(&mut app, acknowledging(&server, 20, 20));
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Player>(player).unwrap().position.x, 0.25);
        assert_eq!(world.get::<Transform>(player).unwrap().translation.x, 0.25);
        let offset = world.get::<VisualErrorOffset>(player).unwrap().0;
        assert!(
            offset.abs_diff_eq(Vec3::new(-0.25, 0.0, 0.0), 1e-6),
            "{offset}"
        );
    }

    #[test]
    fn an_ack_matching_no_pending_input_resyncs_on_the_server_position() {
        let (mut app, player) = app_with_player();
        let server_position = Vec3::new(1.0, 2.0, 3.0);

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: MovementState {
                    position: server_position,
                    ..default()
                },
                orientation: Quat::IDENTITY,
                last_ack_time: 15,
                last_ack_seq: 15,
                inventory: Some(Inventory::new()),
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        assert_eq!(
            app.world().get::<Player>(player).unwrap().position,
            server_position
        );
        assert!(app.world().resource::<UnacknowledgedInputs>().0.is_empty());
    }

    #[test]
    fn unacknowledged_inventory_actions_survive_a_server_update() {
        use shared::players::inventory::InventoryAction;
        use shared::world::{ItemId, ItemStack};

        let (mut app, player) = app_with_player();
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0[1]
            .inventory_actions
            .push(InventoryAction::LeftClickSlot(0));
        let dirt = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 5,
        };
        let mut server_inventory = Inventory::new();
        server_inventory.inner.insert(0, dirt);

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: MovementState::default(),
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: Some(server_inventory),
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        let mut expected = Inventory::new();
        expected.floating = Some(dirt);
        assert_eq!(
            app.world().get::<Player>(player).unwrap().inventory,
            expected
        );
        assert_eq!(*app.world().resource::<Inventory>(), expected);
    }

    /// The own update of the server acknowledging the input `seq`, with `inventory`.
    fn own_update(seq: u32, inventory: Inventory) -> PlayerUpdateEvent {
        PlayerUpdateEvent {
            id: PLAYER_ID,
            tick: u64::from(seq),
            movement: MovementState::default(),
            orientation: Quat::IDENTITY,
            last_ack_time: u64::from(seq),
            last_ack_seq: seq,
            inventory: Some(inventory),
            open_chest: None,
            open_furnace: None,
            open_chest_half: None,
            health: shared::players::game_mode::MAX_HEALTH,
            air: shared::players::air::MAX_AIR,
            food: shared::players::hunger::MAX_FOOD,
            experience: Default::default(),
            burning_ticks: 0,
            game_mode: Default::default(),
            death_cause: None,
            swinging: false,
            eat_ms: 0,
            held: None,
            worn: Default::default(),
            passives: Default::default(),
            wings: None,
            cape: false,
            off_hand: None,
            effects: Default::default(),
            parries: 0,
            hand_uses: Default::default(),
        }
    }

    /// At 100 ms of round trip, the client places the last two blocks of its stack before the
    /// server tells it of the first: the inventory the server sends after the first (one block
    /// left) has the second taken from it again, and no block comes back in hand, which would
    /// let the player predict a third, a ghost.
    #[test]
    fn the_last_two_blocks_of_a_stack_placed_within_a_round_trip_never_come_back() {
        use shared::players::consumption::Consumption;
        use shared::world::{ItemId, ItemStack};

        let dirt = |nb| ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb,
        };
        let placed = Consumption {
            slot: 0,
            item: ItemId::Dirt,
            count: 1,
            left: None,
        };
        for consumed in [true, false] {
            let (mut app, player) = app_with_player();
            // the inputs 10 and 20 each placed one of the two blocks left
            for input in &mut app.world_mut().resource_mut::<UnacknowledgedInputs>().0 {
                if consumed {
                    input.consumed = vec![placed];
                }
            }
            let mut after_first = Inventory::new();
            after_first.inner.insert(0, dirt(1));
            deliver(&mut app, own_update(10, after_first));
            app.update();
            let left = app
                .world()
                .get::<Player>(player)
                .unwrap()
                .inventory
                .inner
                .get(&0)
                .copied();
            if consumed {
                assert_eq!(left, None, "the second block stays placed");
                assert!(app.world().resource::<Inventory>().inner.is_empty());
            } else {
                assert_eq!(left, Some(dirt(1)), "without the replay, it comes back");
            }
        }
    }

    /// The clicks of a frame are predicted after its steps, which the server simulates one by
    /// one: the wait before the next block the client placed is moved to the server's.
    #[test]
    fn the_wait_before_the_next_block_placed_follows_the_servers() {
        let mut player = Player::new(PLAYER_ID, "me".into(), Vec3::ZERO, Transform::default());
        let mut inputs = vec![input(10), input(20)];
        inputs[0].predicted_place_wait = Some(200);
        let mut own = own_snapshot(1, 10, 0).own.unwrap();
        own.place_wait_ms = 184;
        // the client placed 16 ms after the server: it places the next one 16 ms sooner
        player.place_wait_ms = 150;
        align_place_wait(&mut player, &own, &mut inputs);
        assert_eq!(player.place_wait_ms, 134);
        // once
        align_place_wait(&mut player, &own, &mut inputs);
        assert_eq!(player.place_wait_ms, 134);
        // the button released (no wait), or a wait only a release ends: left alone
        inputs[0].predicted_place_wait = Some(200);
        player.place_wait_ms = 0;
        align_place_wait(&mut player, &own, &mut inputs);
        assert_eq!(player.place_wait_ms, 0);
        own.place_wait_ms = u16::MAX;
        player.place_wait_ms = 150;
        align_place_wait(&mut player, &own, &mut inputs);
        assert_eq!(player.place_wait_ms, 150);
    }

    #[test]
    fn a_replay_of_the_unacknowledged_inventory_actions_reports_none_of_them() {
        use crate::player::InventoryActionPredicted;
        use shared::players::inventory::InventoryAction;

        let (mut app, _) = app_with_player();
        app.add_message::<InventoryActionPredicted>();
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0[1]
            .inventory_actions
            .push(InventoryAction::TakeCraftResult);

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: MovementState::default(),
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: Some(Inventory::new()),
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        // The live prediction reported it once already
        let messages = app.world().resource::<Messages<InventoryActionPredicted>>();
        assert!(messages.is_empty());
    }

    #[test]
    fn unacknowledged_chest_actions_are_replayed_once_on_the_chest_the_server_sends() {
        use shared::players::inventory::{InventoryAction, CHEST_SLOT_START};
        use shared::world::{Container, ItemId, ItemStack};

        let chest = IVec3::new(0, 0, -2);
        let stone = ItemStack {
            item_id: ItemId::Stone,
            item_type: ItemId::Stone.get_default_type(),
            nb: 4,
        };
        let (mut app, player) = app_with_player();
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        blocks.fill_box(chest, chest, BlockId::Chest);
        // The client already predicted the click: the stone is in its cursor, not in its chest
        blocks.insert_container(chest, Container::default());
        app.world_mut().resource_mut::<ClientWorldMap>().blocks = blocks;
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0[1]
            .inventory_actions
            .push(InventoryAction::LeftClickSlot(CHEST_SLOT_START));
        let mut server_inventory = Inventory::new();
        server_inventory.open_chest = Some(chest);
        let mut server_chest = Container::default();
        server_chest.slots[0] = Some(stone);

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: MovementState::default(),
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: Some(server_inventory),
                open_chest: Some(Box::new(server_chest)),
                open_furnace: None,
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        let inventory = &app.world().get::<Player>(player).unwrap().inventory;
        assert_eq!(inventory.floating, Some(stone));
        assert_eq!(inventory.open_chest, Some(chest));
        assert_eq!(
            app.world()
                .resource::<ClientWorldMap>()
                .blocks
                .container(chest),
            Some(&Container::default())
        );
    }

    #[test]
    fn unacknowledged_furnace_actions_are_replayed_once_on_the_furnace_the_server_sends() {
        use shared::players::inventory::{InventoryAction, FURNACE_INPUT_SLOT};
        use shared::world::{Furnace, ItemId, ItemStack};

        let furnace = IVec3::new(0, 0, -2);
        let sand = ItemStack {
            item_id: ItemId::Sand,
            item_type: ItemId::Sand.get_default_type(),
            nb: 4,
        };
        let (mut app, player) = app_with_player();
        let mut blocks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        blocks.fill_box(furnace, furnace, BlockId::LitFurnace);
        // The client already predicted the click: the sand is in its cursor, not in its furnace
        blocks.insert_furnace(furnace, Furnace::default());
        app.world_mut().resource_mut::<ClientWorldMap>().blocks = blocks;
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0[1]
            .inventory_actions
            .push(InventoryAction::LeftClickSlot(FURNACE_INPUT_SLOT));
        let mut server_inventory = Inventory::new();
        server_inventory.open_furnace = Some(furnace);
        let server_furnace = Furnace {
            input: Some(sand),
            burn_left: 30,
            cook: 12,
            ..Default::default()
        };

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: MovementState::default(),
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: Some(server_inventory),
                open_chest: None,
                open_furnace: Some(Box::new(server_furnace)),
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        let inventory = &app.world().get::<Player>(player).unwrap().inventory;
        assert_eq!(inventory.floating, Some(sand));
        assert_eq!(inventory.open_furnace, Some(furnace));
        // Its input taken out, the furnace has nothing cooking any more
        let expected = Furnace {
            burn_left: 30,
            ..Default::default()
        };
        assert_eq!(
            app.world()
                .resource::<ClientWorldMap>()
                .blocks
                .furnace(furnace),
            Some(&expected)
        );
    }

    #[test]
    fn a_queued_frame_takes_its_inventory_actions_along() {
        use shared::players::inventory::InventoryAction;

        let mut app = App::new();
        app.add_message::<LocalPlayerMoved>()
            .add_message::<crate::spells::LocalCast>()
            .add_message::<crate::player::blows::LocalSwing>()
            .add_message::<crate::world::BlockChanged>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<PlayerTickInputsBuffer>()
            .init_resource::<CurrentFrameInputs>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::SpectatorCamera>()
            .insert_resource(KeyMap {
                map: BTreeMap::new(),
            })
            .add_systems(Update, player_movement_system);
        app.world_mut().spawn((
            Player::new(PLAYER_ID, "me".into(), Vec3::ZERO, Transform::default()),
            Transform::default(),
            CurrentPlayerMarker {},
        ));
        let mut frame = app.world_mut().resource_mut::<CurrentFrameInputs>();
        frame.0.delta_ms = 16;
        frame.0.inventory_actions.push(InventoryAction::Close);

        app.update();

        let queued = &app.world().resource::<PlayerTickInputsBuffer>().buffer;
        assert_eq!(queued[0].inventory_actions, [InventoryAction::Close]);
        // Taken by the queued frame: the next frame does not send them again
        let frame = app.world().resource::<CurrentFrameInputs>();
        assert!(frame.0.inventory_actions.is_empty());
    }

    /// Frames between two network ticks of the client.
    const FRAMES_PER_TICK: u32 = 3;
    /// Ticks an input takes to reach the server, and an update to come back.
    const LATENCY_TICKS: u32 = 2;
    /// Uneven frame times: what the player rests at depends on them.
    const FRAME_TIMES_MS: [u64; 7] = [16, 17, 15, 18, 16, 21, 16];

    #[derive(Resource, Default)]
    struct Script {
        time_ms: u64,
        delta_ms: u64,
    }

    /// Gives the frame the scripted time instead of the one of the system clock, and the fixed
    /// steps it holds (`SimClock`).
    fn scripted_clock(
        script: Res<Script>,
        mut frame: ResMut<CurrentFrameInputs>,
        mut clock: ResMut<crate::player::sim_clock::SimClock>,
        buffer: Res<PlayerTickInputsBuffer>,
    ) {
        clock.advance(script.delta_ms as f64 / 1000.0);
        frame.0.time_ms = script.time_ms;
        frame.0.delta_ms = clock.frame_ms(buffer.last_seq);
    }

    /// Gives the frame the yaw of the player's camera, as the gathering of the inputs does
    /// with the camera, placed from it by `camera_control_system` in the previous frame.
    fn camera_into_the_frame(
        cameras: Query<&CameraController>,
        mut frame: ResMut<CurrentFrameInputs>,
    ) {
        if let Ok(camera) = cameras.single() {
            frame.0.camera.rotation = Quat::from_rotation_y(camera.angle_x);
        }
    }

    /// A stone floor whose top is at y = 64, in loaded chunks.
    fn flat_world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-64, 48, -64), IVec3::new(63, 95, 63));
        world.fill_box(
            IVec3::new(-64, 60, -64),
            IVec3::new(63, 63, 63),
            BlockId::Stone,
        );
        world
    }

    /// The flat world with two walls and the portals of player 7 on them: the blue one facing
    /// +Z, its plane z = -3, at x in 0..2; the orange one facing -X, its plane x = 10, at z in
    /// 0..2. Through the blue one, north (-Z) turns into west (-X): a quarter turn to the left.
    fn portal_world() -> ChunkMap {
        use shared::world::{FaceDirection, Portal, PortalColor};

        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-3, 64, -4),
            IVec3::new(4, 68, -4),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(10, 64, -6),
            IVec3::new(10, 68, 6),
            BlockId::Stone,
        );
        let portals = world.portals_mut();
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 64, -4),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        });
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(10, 64, 0),
            face: FaceDirection::MinusX,
            up: FaceDirection::PlusY,
        });
        world
    }

    /// The yaw of the player's camera.
    fn camera_yaw(app: &mut App) -> f32 {
        let world = app.world_mut();
        world
            .query::<&CameraController>()
            .single(world)
            .unwrap()
            .angle_x
    }

    /// The local player five centimetres in front of the blue portal of `portal_world`,
    /// walking into it, and its camera, looking north.
    fn walking_into_the_blue_portal() -> App {
        let mut app = App::new();
        app.add_message::<LocalPlayerMoved>()
            .add_message::<crate::spells::LocalCast>()
            .add_message::<crate::player::blows::LocalSwing>()
            .add_message::<crate::world::BlockChanged>()
            .insert_resource(ClientWorldMap {
                blocks: portal_world(),
                ..default()
            })
            .init_resource::<PlayerTickInputsBuffer>()
            .init_resource::<CurrentFrameInputs>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::SpectatorCamera>()
            .insert_resource(KeyMap {
                map: BTreeMap::from([(GameAction::MoveForward, vec![KeyCode::KeyW])]),
            })
            .add_systems(Update, player_movement_system);
        // Five centimetres in front of the blue portal, walking into it
        let position = Vec3::new(1.0, 64.9, -2.95);
        app.world_mut().spawn((
            Player::new(PLAYER_ID, "me".into(), position, Transform::default()),
            Transform::default(),
            CurrentPlayerMarker {},
        ));
        app.world_mut()
            .spawn((Camera::default(), CameraController::default()));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<CurrentFrameInputs>()
            .0
            .delta_ms = 16;
        app
    }

    #[test]
    fn a_predicted_crossing_turns_the_camera() {
        let mut app = walking_into_the_blue_portal();
        let yaw = camera_yaw(&mut app);

        app.update();

        let world = app.world_mut();
        let player = world
            .query_filtered::<&Player, With<CurrentPlayerMarker>>()
            .single(world)
            .unwrap();
        assert!(player.position.x < 10.0, "{}", player.position);
        let turned = camera_yaw(&mut app) - yaw;
        assert!(
            (turned - std::f32::consts::FRAC_PI_2).abs() < 1e-5,
            "{turned}"
        );
    }

    /// A frame of several fixed steps across a portal: the steps after the crossing walk the
    /// way the player came out, west out of the orange portal, not on north along its wall, and
    /// tell the server so.
    #[test]
    fn the_steps_of_a_frame_after_a_crossing_go_the_way_the_player_came_out() {
        use crate::player::sim_clock::SimClock;

        let mut app = walking_into_the_blue_portal();
        let mut clock = SimClock::default();
        assert_eq!(clock.advance(6.0 * shared::REALTIME_TICK_SECS), 6);
        app.insert_resource(clock);

        app.update();

        let moves: Vec<LocalPlayerMoved> = app
            .world_mut()
            .resource_mut::<Messages<LocalPlayerMoved>>()
            .drain()
            .collect();
        assert_eq!(moves.len(), 6);
        let crossing = moves.iter().position(|step| step.through_portal).unwrap();
        assert!(crossing < 4, "crossed at step {crossing}");
        for step in &moves[crossing + 1..] {
            let (from, to) = (step.from.position, step.to.position);
            assert!(to.x < from.x, "{from} to {to}");
            assert!((to.z - from.z).abs() < 1e-5, "{from} to {to}");
        }
        let queued = &app.world().resource::<PlayerTickInputsBuffer>().buffer;
        for input in &queued[crossing + 1..] {
            let forward = input.camera.forward();
            assert!(forward.x < -0.9999, "{forward}");
        }
    }

    /// A frame that stalled past `MAX_STEPS_PER_FRAME` steps first plays those the server made up
    /// meanwhile, the inputs of the client missing at their ticks: the keys and the camera of the
    /// last input, without what it did once. The frame's own inputs come after them, numbered
    /// after theirs, rather than in their place, which the server would drop as late.
    #[test]
    fn a_stalled_frame_first_plays_the_steps_the_server_made_up_from_the_last_keys() {
        use crate::player::sim_clock::{SimClock, MAX_STEPS_PER_FRAME};
        use shared::MAX_COAST_TICKS;

        let mut app = walking_into_the_blue_portal();
        // far from the portal
        let world = app.world_mut();
        world
            .query_filtered::<&mut Player, With<CurrentPlayerMarker>>()
            .single_mut(world)
            .unwrap()
            .position
            .z -= 5.0;
        // a step walking
        let mut clock = SimClock::default();
        clock.advance(shared::REALTIME_TICK_SECS);
        app.insert_resource(clock);
        app.update();
        // then W let go, and a frame of two seconds
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<CurrentFrameInputs>()
            .0
            .inputs
            .clear();
        app.world_mut().resource_mut::<SimClock>().advance(2.0);
        app.update();

        let queued = &app.world().resource::<PlayerTickInputsBuffer>().buffer;
        let walking: Vec<(u32, bool)> = queued
            .iter()
            .map(|input| (input.seq, input.is_pressed(NetworkAction::MoveForward)))
            .collect();
        let expected: Vec<(u32, bool)> = (1..=1 + MAX_COAST_TICKS + MAX_STEPS_PER_FRAME)
            .map(|seq| (seq, seq <= 1 + MAX_COAST_TICKS))
            .collect();
        assert_eq!(walking, expected);
        for made_up in &queued[1..=MAX_COAST_TICKS as usize] {
            assert_eq!(made_up.camera, queued[0].camera);
        }
    }

    /// The server made up the inputs of ticks the client had not reached, its frames late
    /// (`OwnMotion::inputs_made_up`): their moves are in the server's state, and the next input
    /// the client predicts follows them rather than playing them again.
    #[test]
    fn the_next_input_follows_those_the_server_made_up_ahead_of_the_client() {
        let (mut app, _) = app_with_player();
        app.world_mut()
            .resource_mut::<PlayerTickInputsBuffer>()
            .last_seq = 20;
        let mut coasting = own_snapshot(1, 23, 20);
        coasting.own.as_mut().unwrap().inputs_made_up = 3;
        app.world_mut()
            .resource_mut::<PlayerNews>()
            .snapshot(coasting);

        app.update();

        let buffer = app.world().resource::<PlayerTickInputsBuffer>();
        assert_eq!(buffer.next_seq(), 24);

        // and an acknowledgement the client is ahead of leaves its numbers as they are
        app.world_mut()
            .resource_mut::<PlayerTickInputsBuffer>()
            .last_seq = 30;
        app.world_mut()
            .resource_mut::<PlayerNews>()
            .snapshot(own_snapshot(2, 26, 20));
        app.update();
        assert_eq!(
            app.world().resource::<PlayerTickInputsBuffer>().next_seq(),
            31
        );
    }

    #[test]
    fn a_predicted_fall_through_a_floor_portal_sets_the_camera_upright() {
        use shared::world::{FaceDirection, Portal, PortalColor};

        // The blue portal on the floor, its up north, the orange one on a wall facing south
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(8, 64, -20),
            IVec3::new(15, 69, -20),
            BlockId::Stone,
        );
        let portals = world.portals_mut();
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 63, -1),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        });
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(11, 64, -20),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        });
        let mut app = App::new();
        app.add_message::<LocalPlayerMoved>()
            .add_message::<crate::spells::LocalCast>()
            .add_message::<crate::player::blows::LocalSwing>()
            .add_message::<crate::world::BlockChanged>()
            .insert_resource(ClientWorldMap {
                blocks: world,
                ..default()
            })
            .init_resource::<PlayerTickInputsBuffer>()
            .init_resource::<CurrentFrameInputs>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::SpectatorCamera>()
            .insert_resource(KeyMap {
                map: BTreeMap::new(),
            })
            .add_systems(Update, player_movement_system);
        // Falling fast, a hair above the floor portal, looking north and 45 degrees down
        let position = Vec3::new(1.0, 64.05, -1.5);
        let mut player = Player::new(PLAYER_ID, "me".into(), position, Transform::default());
        player.velocity = Vec3::new(0.0, -10.0, 0.0);
        app.world_mut()
            .spawn((player, Transform::default(), CurrentPlayerMarker {}));
        app.world_mut()
            .spawn((Camera::default(), CameraController::default()));
        let mut inputs = app.world_mut().resource_mut::<CurrentFrameInputs>();
        inputs.0.delta_ms = 16;
        inputs.0.camera = Transform::from_translation(position + Vec3::Y * 0.8)
            .looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y);

        app.update();

        // Out of the wall, looking south and 45 degrees up
        let world = app.world_mut();
        let controller = world.query::<&CameraController>().single(world).unwrap();
        assert!(
            (controller.angle_y + std::f32::consts::FRAC_PI_4).abs() < 1e-4,
            "{}",
            controller.angle_y
        );
        assert!(controller.angle_x.cos() < -0.9999, "{}", controller.angle_x);
    }

    #[test]
    fn a_replay_crossing_a_portal_does_not_turn_the_camera() {
        let (mut app, player) = app_with_player();
        app.world_mut().resource_mut::<ClientWorldMap>().blocks = portal_world();
        app.world_mut()
            .spawn((Camera::default(), CameraController::default()));
        let yaw = camera_yaw(&mut app);
        // Walking north: the client predicted the player further from the portal than the
        // server has it, and did not cross; replayed from the server's state, it crosses
        let walking = |time_ms: u64| PlayerFrameInput {
            seq: time_ms as u32,
            time_ms,
            delta_ms: 16,
            inputs: [NetworkAction::MoveForward].into_iter().collect(),
            ..default()
        };
        app.world_mut().resource_mut::<UnacknowledgedInputs>().0 =
            vec![walking(10), walking(20), walking(30)];
        let server = MovementState {
            position: Vec3::new(1.0, 64.9, -2.9),
            on_ground: true,
            ..default()
        };

        deliver(
            &mut app,
            PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: 0,
                movement: server,
                orientation: Quat::IDENTITY,
                last_ack_time: 10,
                last_ack_seq: 10,
                inventory: None,
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: shared::players::game_mode::MAX_HEALTH,
                air: shared::players::air::MAX_AIR,
                food: shared::players::hunger::MAX_FOOD,
                experience: Default::default(),
                burning_ticks: 0,
                game_mode: Default::default(),
                death_cause: None,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            },
        );
        app.update();

        // Out of the orange portal, but the camera kept its yaw: the live prediction turns it
        let position = app.world().get::<Player>(player).unwrap().position;
        assert!(position.x < 10.0 && position.z > -1.0, "{position}");
        assert_eq!(camera_yaw(&mut app), yaw);
    }

    /// The frames of the local player and the server simulating its inputs, without the
    /// network in between: the real client systems run in their order, and what they upload is
    /// handed to a server player `LATENCY_TICKS` later, whose updates come back as late.
    struct Session {
        app: App,
        player: Entity,
        server_player: Player,
        server_world: ChunkMap,
        /// Inputs and updates in flight, with the tick they arrive at.
        to_server: VecDeque<(u32, PlayerFrameInput)>,
        to_client: VecDeque<(u32, PlayerUpdateEvent)>,
        uploaded_until: u32,
        time_ms: u64,
        frame: u32,
        /// Whether the server sends each of its updates twice.
        repeats_updates: bool,
        /// Updates acknowledging an input the client had predicted, and those among them
        /// that differ from the prediction.
        checked_updates: u32,
        corrections: u32,
    }

    impl Session {
        fn new(spawn: Vec3) -> Self {
            let mut app = App::new();
            app.init_resource::<PlayerNews>()
                .init_resource::<OwnSync>()
                .add_message::<LocalPlayerMoved>()
                .add_message::<crate::spells::LocalCast>()
                .add_message::<crate::player::blows::LocalSwing>()
                .add_message::<crate::world::BlockChanged>()
                .insert_resource(ClientWorldMap {
                    blocks: flat_world(),
                    ..default()
                })
                .insert_resource(Inventory::new())
                .init_resource::<UnacknowledgedInputs>()
                .init_resource::<PlayerTickInputsBuffer>()
                .init_resource::<CurrentFrameInputs>()
                .init_resource::<SyncTime>()
                .init_resource::<Script>()
                .init_resource::<crate::player::sim_clock::SimClock>()
                .init_resource::<crate::player::sim_clock::LatchedInput>()
                .init_resource::<crate::player::smoothing::StepBack>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .insert_resource(UIMode::Closed)
                .init_resource::<crate::camera::staging::SpectatorCamera>()
                .insert_resource(KeyMap {
                    map: BTreeMap::from([
                        (GameAction::MoveForward, vec![KeyCode::KeyW]),
                        (GameAction::Jump, vec![KeyCode::Space]),
                        (GameAction::ToggleFlyMode, vec![KeyCode::KeyF]),
                    ]),
                })
                .insert_resource(RenetClient::new(shared::get_shared_renet_config()))
                .insert_resource(TargetServer {
                    address: None,
                    username: None,
                    session_token: Some(PLAYER_ID),
                    state: TargetServerState::FullyReady,
                    connect_token: None,
                })
                .add_systems(PreUpdate, (pre_input_update_system, scripted_clock).chain())
                // the keys of a frame without a step are for the next one
                .add_systems(Last, crate::player::sim_clock::latch_frame_input)
                // as in the game: the inputs of the frame are sent once simulated
                .add_systems(
                    Update,
                    (
                        camera_into_the_frame,
                        player_movement_system.run_if(local_player_is_simulated),
                        upload_player_inputs_system,
                        update_players_system,
                    )
                        .chain(),
                );
            app.world_mut()
                .spawn((Camera::default(), CameraController::default()));
            let player = Player::new(PLAYER_ID, "me".into(), spawn, Transform::default());
            let entity = app
                .world_mut()
                .spawn((player.clone(), Transform::default(), CurrentPlayerMarker {}))
                .id();
            Self {
                app,
                player: entity,
                server_player: player,
                server_world: flat_world(),
                to_server: VecDeque::new(),
                to_client: VecDeque::new(),
                uploaded_until: 0,
                time_ms: 1_000_000,
                frame: 0,
                repeats_updates: false,
                checked_updates: 0,
                corrections: 0,
            }
        }

        fn client_player(&self) -> &Player {
            self.app.world().get::<Player>(self.player).unwrap()
        }

        fn set_client_world(&mut self, world: ChunkMap) {
            self.app.world_mut().resource_mut::<ClientWorldMap>().blocks = world;
        }

        fn hold(&mut self, key: KeyCode, held: bool) {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            if held {
                keys.press(key);
            } else {
                keys.release(key);
            }
        }

        fn server_simulates(&mut self, input: &PlayerFrameInput) {
            simulate_player_actions(
                &mut self.server_player,
                &mut self.server_world,
                input,
                CallerType::Server,
            );
            self.server_player.last_input_processed = input.time_ms;
            self.server_player.last_input_seq = input.seq;
        }

        /// One tick of the server: the inputs that arrived are simulated, then answered.
        fn server_tick(&mut self, tick: u32) {
            while self.to_server.front().is_some_and(|(at, _)| *at <= tick) {
                let (_, input) = self.to_server.pop_front().unwrap();
                self.server_simulates(&input);
            }
            let update = PlayerUpdateEvent {
                id: PLAYER_ID,
                tick: u64::from(tick),
                movement: self.server_player.movement_state(),
                orientation: Quat::IDENTITY,
                last_ack_time: self.server_player.last_input_processed,
                last_ack_seq: self.server_player.last_input_seq,
                inventory: Some(Inventory::new()),
                open_chest: None,
                open_furnace: None,
                open_chest_half: None,
                health: self.server_player.health,
                air: self.server_player.air,
                food: self.server_player.food,
                experience: Default::default(),
                burning_ticks: self.server_player.burning_ticks,
                game_mode: self.server_player.game_mode,
                death_cause: self.server_player.death_cause,
                swinging: false,
                eat_ms: 0,
                held: None,
                worn: Default::default(),
                passives: Default::default(),
                wings: None,
                cape: false,
                off_hand: None,
                effects: Default::default(),
                parries: 0,
                hand_uses: Default::default(),
            };
            for _ in 0..=u32::from(self.repeats_updates) {
                self.to_client
                    .push_back((tick + LATENCY_TICKS, update.clone()));
            }
        }

        /// Hands the client the next update that arrived, one per frame, after checking it
        /// against what the client predicted for the input it acknowledges.
        fn deliver_update(&mut self, tick: u32) {
            if self.to_client.front().is_none_or(|(at, _)| *at > tick) {
                return;
            }
            let (_, update) = self.to_client.pop_front().unwrap();
            let predicted = self
                .app
                .world()
                .resource::<UnacknowledgedInputs>()
                .0
                .iter()
                .find(|input| input.seq == update.last_ack_seq)
                .map(|input| input.predicted);
            if let Some(predicted) = predicted {
                self.checked_updates += 1;
                self.corrections += u32::from(!predicted.approx_eq(&update.movement));
            }
            deliver(&mut self.app, update);
        }

        fn frame(&mut self) {
            let delta_ms = FRAME_TIMES_MS[self.frame as usize % FRAME_TIMES_MS.len()];
            self.frame += 1;
            self.time_ms += delta_ms;
            let tick = self.frame / FRAMES_PER_TICK;
            if self.frame.is_multiple_of(FRAMES_PER_TICK) {
                self.server_tick(tick);
            }
            self.deliver_update(tick);

            *self.app.world_mut().resource_mut::<Script>() = Script {
                time_ms: self.time_ms,
                delta_ms,
            };
            self.app.update();
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();

            let uploaded: Vec<_> = self
                .app
                .world()
                .resource::<UnacknowledgedInputs>()
                .0
                .iter()
                .filter(|input| input.seq > self.uploaded_until)
                .cloned()
                .collect();
            for input in uploaded {
                self.uploaded_until = input.seq;
                self.to_server.push_back((tick + LATENCY_TICKS, input));
            }
        }

        /// Lets the server simulate every input the client has recorded, then checks that the
        /// client is exactly where the server ends up.
        fn assert_the_client_predicted_the_server(mut self) {
            let in_flight: Vec<_> = self.to_server.drain(..).map(|(_, input)| input).collect();
            let not_uploaded = self
                .app
                .world()
                .resource::<PlayerTickInputsBuffer>()
                .buffer
                .clone();
            for input in in_flight.iter().chain(&not_uploaded) {
                self.server_simulates(input);
            }
            assert_eq!(
                self.client_player().movement_state(),
                self.server_player.movement_state()
            );
        }
    }

    /// The whole start of a session: the terrain arrives after the first frames, the player
    /// falls from its spawn, lands, walks and jumps.
    #[test]
    fn a_session_start_is_predicted_without_a_single_correction() {
        let mut session = Session::new(Vec3::new(0.5, 70.0, 0.5));
        session.set_client_world(ChunkMap::default());
        session.hold(KeyCode::KeyW, true);

        for frame in 0..400 {
            if frame == 20 {
                session.set_client_world(flat_world());
            }
            session.hold(KeyCode::Space, (120..200).contains(&frame));
            session.frame();
        }

        assert!(session.checked_updates > 100);
        assert_eq!(session.corrections, 0);
        let end = session.client_player().position;
        assert!(end.z < -20.0 && (end.y - 64.9).abs() < 0.05, "{end:?}");
        session.assert_the_client_predicted_the_server();
    }

    /// A swim across a pool and onto its shore: sinking, swimming up and climbing out are
    /// predicted as the server simulates them.
    #[test]
    fn a_swim_is_predicted_without_a_single_correction() {
        let pool = || {
            let mut world = flat_world();
            world.fill_box(
                IVec3::new(-64, 64, -64),
                IVec3::new(63, 66, 63),
                BlockId::Water,
            );
            // The shore, one block above the water
            world.fill_box(
                IVec3::new(-64, 64, -64),
                IVec3::new(63, 67, -20),
                BlockId::Stone,
            );
            world
        };
        let mut session = Session::new(Vec3::new(0.5, 70.0, 0.5));
        session.set_client_world(pool());
        session.server_world = pool();
        session.hold(KeyCode::KeyW, true);

        for frame in 0..600 {
            session.hold(KeyCode::Space, (150..450).contains(&frame));
            session.frame();
        }

        assert!(session.checked_updates > 150);
        assert_eq!(session.corrections, 0);
        let end = session.client_player().position;
        assert!(end.z < -20.0 && (end.y - 68.9).abs() < 0.05, "{end:?}");
        session.assert_the_client_predicted_the_server();
    }

    /// A walk into the blue portal, out of the orange one and on, westward: the server crosses
    /// as the client predicted, and the camera turns once.
    #[test]
    fn a_walk_through_a_portal_is_predicted_without_a_single_correction() {
        let mut session = Session::new(Vec3::new(1.0, 64.9, 0.5));
        session.set_client_world(portal_world());
        session.server_world = portal_world();
        session.hold(KeyCode::KeyW, true);

        let mut yaws = Vec::new();
        for _ in 0..200 {
            session.frame();
            yaws.push(camera_yaw(&mut session.app));
        }

        assert!(session.checked_updates > 50);
        assert_eq!(session.corrections, 0);
        let turns: Vec<_> = yaws.windows(2).filter(|pair| pair[0] != pair[1]).collect();
        assert_eq!(turns.len(), 1, "{turns:?}");
        assert!((yaws[199] - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let end = session.client_player().position;
        assert!(end.x < 0.0 && (end.z - 1.0).abs() < 0.05, "{end:?}");
        session.assert_the_client_predicted_the_server();
    }

    /// The server moves the player by itself, and the player toggles the fly mode before
    /// hearing of it: one correction, from which the pending inputs are replayed exactly.
    fn a_move_made_by_the_server_alone(repeats_updates: bool) {
        let mut session = Session::new(Vec3::new(0.5, 64.9, 0.5));
        session.repeats_updates = repeats_updates;
        // A creative player, which may fly, as the client learns from the first update
        session.server_player.game_mode = shared::players::game_mode::GameMode::Creative;
        session.hold(KeyCode::KeyW, true);

        for frame in 0..200 {
            if frame == 100 {
                session.server_player.position.y += 3.0;
                session.hold(KeyCode::KeyF, true);
            }
            session.hold(KeyCode::Space, (101..140).contains(&frame));
            session.frame();
        }

        assert_eq!(session.corrections, 1);
        assert!(session.client_player().is_flying);
        session.assert_the_client_predicted_the_server();
    }

    #[test]
    fn a_move_made_by_the_server_alone_is_corrected_once() {
        a_move_made_by_the_server_alone(false);
    }

    #[test]
    fn a_repeated_acknowledgement_does_not_repeat_the_correction() {
        a_move_made_by_the_server_alone(true);
    }

    /// The flat world with a stone wall at x = 3..=4 along the z axis, and on its west face a
    /// gravity crystal at (2, 65, 0) pulling east: its field holds x -1..=2, y 61..=69,
    /// z -4..=4, across the walk north at x = 0.5.
    fn crystal_world() -> ChunkMap {
        use shared::gravity::Gravity;
        use shared::world::{BlockData, BlockDirection};
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(3, 64, -30),
            IVec3::new(4, 75, 20),
            BlockId::Stone,
        );
        let face = BlockDirection::toward(Gravity::East.pull()).unwrap();
        world.set_block(
            IVec3::new(2, 65, 0),
            BlockData::new(BlockId::GravityCrystal, face),
        );
        world
    }

    /// A walk north into the field of a crystal: the client turns east, lands on the wall and
    /// walks along it, at the same inputs as the server.
    #[test]
    fn a_walk_into_the_field_of_a_crystal_is_predicted_without_a_single_correction() {
        use shared::gravity::Gravity;
        let mut session = Session::new(Vec3::new(0.5, 64.9, 8.5));
        session.set_client_world(crystal_world());
        session.server_world = crystal_world();
        session.hold(KeyCode::KeyW, true);

        let mut turned_at = None;
        for frame in 0..200 {
            session.frame();
            if session.client_player().gravity == Gravity::East {
                turned_at.get_or_insert(frame);
            }
        }

        assert!(turned_at.is_some(), "the walk turned east");
        assert!(session.checked_updates > 50);
        assert_eq!(session.corrections, 0);
        session.assert_the_client_predicted_the_server();
    }

    /// The server moves the player back alone just before the border: the inputs the client
    /// replays from the server's state cross it, and the prediction ends where the server does.
    #[test]
    fn a_replay_across_the_border_of_a_field_ends_where_the_server_does() {
        use shared::gravity::Gravity;
        let mut session = Session::new(Vec3::new(0.5, 64.9, 8.5));
        session.set_client_world(crystal_world());
        session.server_world = crystal_world();
        session.hold(KeyCode::KeyW, true);

        let (mut corrected, mut turned_after) = (false, false);
        for _ in 0..200 {
            let client_turned = session.client_player().gravity == Gravity::East;
            let server = &mut session.server_player;
            if !corrected && client_turned && server.gravity == Gravity::Down {
                // Pushed back a little, still outside the field, which the client does not
                // foresee: it has crossed the border already, and crosses it again in its replay
                server.position.z += 0.25;
                corrected = true;
            }
            session.frame();
            turned_after |= corrected && session.client_player().gravity == Gravity::East;
        }

        assert!(corrected && turned_after);
        assert_eq!(session.corrections, 1);
        session.assert_the_client_predicted_the_server();
    }

    fn own_snapshot(tick: u64, last_ack_seq: u32, inventory_seq: u32) -> PlayerSnapshot {
        PlayerSnapshot {
            tick,
            own: Some(OwnMotion {
                last_ack_seq,
                last_ack_time: 0,
                last_ack_tick: 0,
                inventory_seq,
                movement: MovementState::default(),
                orientation: Quat::IDENTITY,
                parries: 0,
                inputs_made_up: 0,
                input_buffer_margin: 0,
                place_wait_ms: 0,
            }),
            others: Vec::new(),
        }
    }

    fn own_inventory(seq: u32) -> OwnInventory {
        OwnInventory {
            seq,
            inventory: Inventory::new(),
            open_chest: None,
            open_chest_half: None,
            open_furnace: None,
        }
    }

    /// The snapshots travel unreliable and unordered: one that comes after a later one, or
    /// twice, is dropped, and a clock set back (a later tick before) does not make it stale.
    #[test]
    fn a_state_of_the_own_player_that_came_late_or_twice_is_dropped() {
        let mut sync = OwnSync::default();
        assert!(sync.take(&own_snapshot(10, 5, 0)).is_some());
        assert!(sync.take(&own_snapshot(9, 4, 0)).is_none(), "late");
        assert!(sync.take(&own_snapshot(10, 5, 0)).is_none(), "twice");
        assert!(
            sync.take(&own_snapshot(11, 5, 0)).is_some(),
            "no input since"
        );
        assert!(
            sync.take(&own_snapshot(3, 6, 0)).is_some(),
            "the time set back"
        );
        assert_eq!(sync.acknowledged(), 6);
    }

    /// The inventory comes only when it changes: the inventory actions are replayed on the last
    /// one after the last input it is known to have held through, and from the input that
    /// changed it once a snapshot says a newer one is on its way.
    #[test]
    fn the_inventory_actions_are_replayed_from_the_last_input_the_inventory_held_through() {
        let mut sync = OwnSync::default();
        sync.receive(own_inventory(3));
        assert_eq!(sync.first_needed(3), 3);

        // the inventory of the server did not change through the input 7
        sync.take(&own_snapshot(1, 7, 3)).unwrap();
        assert_eq!(sync.first_needed(7), 7);

        // the input 8 changed it, and the input 9 did not again: the new one is on its way
        sync.take(&own_snapshot(2, 9, 8)).unwrap();
        assert_eq!(
            sync.first_needed(9),
            8,
            "replayed on the old one from the input 8"
        );

        sync.receive(own_inventory(8));
        assert_eq!(sync.first_needed(9), 9, "it held through the input 9");
    }

    /// An input that comes late is made up by the server, which acknowledges its number, even
    /// one the client has not reached, before it applies the click it carried: the click stays
    /// predicted until an input the server took says it holds it.
    #[test]
    fn a_click_of_an_input_the_server_made_up_is_not_taken_back() {
        use shared::players::inventory::InventoryAction;
        use shared::world::{ItemId, ItemStack};

        let (mut app, _) = app_with_player();
        let mut click = input(20);
        click.inventory_actions = vec![InventoryAction::LeftClickSlot(0)];
        app.insert_resource(UnacknowledgedInputs(vec![input(10), click]));
        let sticks = ItemStack {
            item_id: ItemId::Stick,
            item_type: ItemId::Stick.get_default_type(),
            nb: 3,
        };
        let mut before = own_inventory(10);
        before.inventory.inner.insert(0, sticks);
        let held = |app: &App| app.world().resource::<Inventory>().floating;
        let mut news = app.world_mut().resource_mut::<PlayerNews>();
        news.inventory = Some(before);
        news.snapshot(own_snapshot(1, 10, 10));
        app.update();
        assert_eq!(held(&app), Some(sticks), "predicted");

        let mut coasting = own_snapshot(2, 22, 10);
        coasting.own.as_mut().unwrap().inputs_made_up = 3;
        app.world_mut()
            .resource_mut::<PlayerNews>()
            .snapshot(coasting);
        app.update();

        assert_eq!(held(&app), Some(sticks), "the click is still on its way");
    }
}
