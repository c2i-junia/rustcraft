//! What the server sends each client of the players (`docs/rfcs/netcode-v2.md`, §2).
//!
//! At each tick, on the unreliable snapshot channel (`PlayerSnapshot`): the motion of the
//! client's own player, for its prediction, and those of the other players in view, at a rate
//! that falls with their distance, when they changed or now and then. A lost snapshot is never
//! sent again: the next one replaces it, and none waits behind another.
//!
//! On the gameplay channel, reliable, only when they changed: what every client sees of each
//! player (`PlayerStateView`), and to its player alone its inventory with what it has open
//! (`OwnInventory`) and what its HUD shows of its body (`OwnVitals`). A client that joins has
//! none of them yet, and gets them all at its first tick.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{
    OwnInventory, OwnMotion, OwnVitals, PlayerId, PlayerMotion, PlayerSlain, PlayerSnapshot,
    PlayerStateView, ServerToClientMessage, PLAYER_MOTIONS_PER_SNAPSHOT, SLAIN_SEEN,
};
use shared::players::air::{bubble, BUBBLES};
use shared::players::Player;
use shared::world::large_chest;
use shared::{state_hash, CHUNK_SIZE, REALTIME_TICKS_PER_SECOND};

use crate::init::RealtimeTick;
use crate::network::extensions::SendGameMessageExtension;
use crate::network::input_queue::InputQueues;
use crate::world::data::ServerWorldMap;

/// Within this distance of the player of a client, in blocks, the motion of another player is
/// sent to it at each real-time tick (60 a second).
pub const FULL_RATE_DISTANCE: f32 = 48.0;
/// Within this one, at every other tick; beyond it, at one tick in four, up to the render
/// distance of the client (and never nearer than this one), past which it is not sent.
pub const HALF_RATE_DISTANCE: f32 = 96.0;
/// The real-time ticks after which the motion of a player that did not change is sent again, for
/// a client that lost it: a second.
pub const HEARTBEAT_TICKS: u64 = REALTIME_TICKS_PER_SECOND;
/// How many times a motion that stopped changing is sent again, at its rate: the last state of a
/// player that stops is not left to a single packet.
pub const SETTLE_REPEATS: u8 = 2;

/// What a client was last sent of the players.
#[derive(Default, Debug)]
pub struct SentPlayers {
    /// The last motion of each other player sent.
    motions: HashMap<PlayerId, SentMotion>,
    /// The hash of the last `PlayerStateView` of each player sent, its own one included.
    views: HashMap<PlayerId, u64>,
    /// The hash of the last `OwnInventory` sent, without its `seq`.
    inventory: Option<u64>,
    /// The `seq` of the last `OwnInventory` sent (`OwnMotion::inventory_seq`).
    inventory_seq: u32,
    /// The hash of what the HUD shows of the last `OwnVitals` sent (`vitals_key`).
    vitals: Option<u64>,
}

impl SentPlayers {
    /// Forgets `player`, which left: if it comes back, the client is sent all of it again.
    pub fn forget(&mut self, player: PlayerId) {
        self.motions.remove(&player);
        self.views.remove(&player);
    }
}

#[derive(Debug)]
struct SentMotion {
    motion: PlayerMotion,
    tick: u64,
    /// How many times it was sent since it last changed.
    repeats: u8,
}

/// Every how many ticks the motion of a player `distance` blocks away is sent: none beyond
/// `culled`.
pub fn motion_period(distance: f32, culled: f32) -> Option<u64> {
    if distance <= FULL_RATE_DISTANCE {
        Some(1)
    } else if distance <= HALF_RATE_DISTANCE {
        Some(2)
    } else if distance <= culled {
        Some(4)
    } else {
        None
    }
}

/// The deaths of the tick (`Player::slain_at`), each taken once, with who is told of it: the
/// players within `SLAIN_SEEN` blocks of where it died, itself included, bots aside.
pub fn take_slain(players: &mut HashMap<PlayerId, Player>) -> Vec<(PlayerId, PlayerSlain)> {
    let slain: Vec<PlayerSlain> = players
        .values_mut()
        .filter_map(|player| {
            let at = player.slain_at.take()?;
            let ahead = player.camera_transform.forward();
            Some(PlayerSlain {
                id: player.id,
                at,
                yaw: f32::atan2(-ahead.x, -ahead.z),
                height: player.height,
            })
        })
        .collect();
    let mut told = Vec::new();
    for player in players.values() {
        if crate::bots::is_bot(player.id) {
            continue;
        }
        for death in &slain {
            if player.position.distance(death.at) <= SLAIN_SEEN || player.id == death.id {
                told.push((player.id, *death));
            }
        }
    }
    told
}

/// Tells the clients of the players who died in the tick (`take_slain`), so that they draw them
/// bursting where they died.
pub fn broadcast_slain_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
) {
    for (to, death) in take_slain(&mut world_map.players) {
        server.send_game_message(to, ServerToClientMessage::PlayerSlain(death));
    }
}

/// Sends each client its snapshot of the real-time tick, and what changed of the players since
/// the last.
pub fn broadcast_player_states_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    (tick, queues): (Option<Res<RealtimeTick>>, Option<Res<InputQueues>>),
) {
    shared::perf_scope!("server.broadcast_players");
    let tick = tick.map_or(0, |tick| tick.0);
    let world_map = world_map.as_mut();
    let mut all_sent = std::mem::take(&mut world_map.sent_players);
    let views: Vec<(PlayerId, PlayerStateView, u64)> = world_map
        .players
        .values()
        .map(|player| {
            let view = state_view(player);
            let hash = state_hash(&view);
            (player.id, view, hash)
        })
        .collect();
    // a spectator is seen by no one: its moves are not sent
    let motions: Vec<(PlayerId, Vec3, PlayerMotion)> = world_map
        .players
        .values()
        .filter(|player| !player.game_mode.is_spectator())
        .map(|player| (player.id, player.position, motion(player)))
        .collect();
    for player in world_map.players.values() {
        // a bot has no connection to send to
        if crate::bots::is_bot(player.id) {
            continue;
        }
        let sent = all_sent.entry(player.id).or_default();
        for (id, view, hash) in &views {
            if sent.views.get(id) != Some(hash) {
                sent.views.insert(*id, *hash);
                server
                    .send_game_message(player.id, ServerToClientMessage::PlayerState(view.clone()));
            }
        }
        let inputs_made_up = queues
            .as_deref()
            .map_or(0, |queues| queues.made_up_in_a_row(player.id));
        send_own_state(player, inputs_made_up, world_map, sent, &mut server);

        let distance = world_map.render_distances.get(player.id) as f32 * CHUNK_SIZE as f32;
        let culled = (distance + CHUNK_SIZE as f32).max(HALF_RATE_DISTANCE);
        let mut others: Vec<(f32, PlayerMotion)> = Vec::new();
        for (id, position, motion) in &motions {
            if *id == player.id {
                continue;
            }
            let distance = position.distance(player.position);
            let Some(period) = motion_period(distance, culled) else {
                continue;
            };
            // the players of a slower rate spread over the ticks
            if (tick.wrapping_add(*id)) % period != 0 {
                continue;
            }
            let last = sent.motions.get(id);
            let changed = last.is_none_or(|last| last.motion != *motion);
            let due = changed
                || last.is_some_and(|last| {
                    last.repeats < SETTLE_REPEATS || tick.abs_diff(last.tick) >= HEARTBEAT_TICKS
                });
            if !due {
                continue;
            }
            let repeats = match last {
                Some(last) if !changed => last.repeats.saturating_add(1),
                _ => 0,
            };
            sent.motions.insert(
                *id,
                SentMotion {
                    motion: *motion,
                    tick,
                    repeats,
                },
            );
            others.push((distance, *motion));
        }
        // the nearest first
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        let own = OwnMotion {
            last_ack_seq: player.last_input_seq,
            last_ack_time: player.last_input_processed,
            last_ack_tick: player.last_input_tick,
            inventory_seq: sent.inventory_seq,
            inputs_made_up,
            movement: player.movement_state(),
            orientation: player.camera_transform.rotation,
            parries: player.parries,
            input_buffer_margin: queues
                .as_deref()
                .map_or(0, |queues| queues.margin(player.id)),
            place_wait_ms: shared::messages::place_wait_to_wire(player.place_wait_ms),
        };
        let mut batches = others.chunks(PLAYER_MOTIONS_PER_SNAPSHOT);
        let first = batches.next().unwrap_or_default();
        server.send_game_message(
            player.id,
            ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                tick,
                own: Some(own),
                others: first.iter().map(|(_, motion)| *motion).collect(),
            }),
        );
        for batch in batches {
            server.send_game_message(
                player.id,
                ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                    tick,
                    own: None,
                    others: batch.iter().map(|(_, motion)| *motion).collect(),
                }),
            );
        }
    }
    world_map.sent_players = all_sent;
}

/// Sends `player` its inventory, with what it has open, and its vitals, when they changed
/// since they were last sent to it. The inventory is after the last input taken: not those made
/// up since (`inputs_made_up`), whose clicks it does not hold.
fn send_own_state(
    player: &Player,
    inputs_made_up: u8,
    world_map: &ServerWorldMap,
    sent: &mut SentPlayers,
    server: &mut RenetServer,
) {
    let chunks = &world_map.chunks;
    let inventory = &player.inventory;
    let open_chest = inventory
        .open_chest
        .and_then(|chest| chunks.container(chest))
        .or_else(|| {
            let pack = inventory.open_pack?;
            if pack == shared::world::ENDER_CHEST_PACK {
                return world_map.ender_chests.get(&player.id);
            }
            world_map.mobs.get(&pack)?.pack.as_deref()
        });
    // the other half of a large chest
    let open_chest_half = inventory.open_chest.and_then(|chest| {
        let (first, second) = large_chest(chunks, chest)?;
        let other = if first == chest { second } else { first };
        chunks.container(other)
    });
    let open_furnace = inventory
        .open_furnace
        .and_then(|furnace| chunks.furnace(furnace));
    let hash = state_hash(&(inventory, open_chest, open_chest_half, open_furnace));
    if sent.inventory != Some(hash) {
        sent.inventory = Some(hash);
        sent.inventory_seq = player
            .last_input_seq
            .saturating_sub(u32::from(inputs_made_up));
        server.send_game_message(
            player.id,
            ServerToClientMessage::OwnInventory(OwnInventory {
                seq: sent.inventory_seq,
                inventory: inventory.clone(),
                open_chest: open_chest.cloned().map(Box::new),
                open_chest_half: open_chest_half.cloned().map(Box::new),
                open_furnace: open_furnace.cloned().map(Box::new),
            }),
        );
    }

    let hash = vitals_key(player);
    if sent.vitals != Some(hash) {
        sent.vitals = Some(hash);
        server.send_game_message(
            player.id,
            ServerToClientMessage::OwnVitals(OwnVitals {
                air: player.air,
                bottle: player.bottle,
                food: player.food,
                experience: player.experience,
                burning_ticks: player.burning_ticks,
                effects: player.effects.clone(),
            }),
        );
    }
}

/// What the HUD shows of the vitals of `player`, which change at each tick while it is under
/// water, burns or has an effect: its bubbles, its bottle, its food, its levels, whether it burns, and the
/// seconds each effect has left. The vitals are sent again when it changes, with their values.
fn vitals_key(player: &Player) -> u64 {
    let bubbles: Vec<u8> = (0..BUBBLES)
        .map(|index| bubble(player.air, index) as u8)
        .collect();
    let effects: Vec<_> = player
        .effects
        .0
        .iter()
        .map(|effect| (effect.kind, effect.level, effect.seconds_left()))
        .collect();
    // the bottle's gauge moves by whole percents
    let bottle = (player.bottle_left() * 100.0) as u32;
    state_hash(&(
        bubbles,
        bottle,
        player.food,
        player.experience,
        player.is_burning(),
        effects,
    ))
}

/// What every client sees of `player` that changes now and then.
pub fn state_view(player: &Player) -> PlayerStateView {
    PlayerStateView {
        id: player.id,
        health: player.health,
        game_mode: player.game_mode,
        death_cause: player.death_cause,
        held: player.inventory.in_hand(player.hotbar_slot),
        worn: player.inventory.worn(),
        passives: player
            .inventory
            .worn_passives(player.game_mode.is_creative()),
        wings: player.inventory.wings(),
        cape: player.inventory.cape(),
        off_hand: player.inventory.off_hand(),
    }
}

/// How the other clients draw `player` at this tick.
pub fn motion(player: &Player) -> PlayerMotion {
    PlayerMotion::of(player)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_of_a_motion_falls_with_the_distance() {
        let culled = 160.0;
        assert_eq!(motion_period(0.0, culled), Some(1));
        assert_eq!(motion_period(FULL_RATE_DISTANCE, culled), Some(1));
        assert_eq!(motion_period(FULL_RATE_DISTANCE + 1.0, culled), Some(2));
        assert_eq!(motion_period(HALF_RATE_DISTANCE + 1.0, culled), Some(4));
        assert_eq!(motion_period(culled + 1.0, culled), None);
    }

    #[test]
    fn a_death_is_told_once_where_it_happened_to_those_near_even_when_brought_back_elsewhere() {
        use shared::players::game_mode::{DamageSource, MAX_HEALTH};
        let player = |id, x: f32| {
            let mut player = Player::new(id, format!("p{id}"), Vec3::new(x, 70.0, 0.0), default());
            player.game_mode = shared::players::game_mode::GameMode::Survival;
            (id, player)
        };
        let near = SLAIN_SEEN / 2.0;
        let far = SLAIN_SEEN * 2.0;
        let mut players: HashMap<PlayerId, Player> =
            [player(1, 0.0), player(2, near), player(3, far)]
                .into_iter()
                .collect();
        assert!(take_slain(&mut players).is_empty(), "nobody died");
        let victim = players.get_mut(&1).unwrap();
        let died_at = victim.position;
        assert!(victim.hurt(MAX_HEALTH, DamageSource::Fall));
        // a game brings it back at once, far from there
        victim.respawn(Vec3::new(far, 70.0, 0.0));
        let mut told = take_slain(&mut players);
        told.sort_by_key(|(to, _)| *to);
        let to: Vec<PlayerId> = told.iter().map(|(to, _)| *to).collect();
        assert_eq!(to, [1, 2], "itself and who is near where it died");
        for (_, death) in &told {
            assert_eq!(death.id, 1);
            assert_eq!(death.at, died_at);
        }
        assert!(take_slain(&mut players).is_empty(), "told once");
    }
}
