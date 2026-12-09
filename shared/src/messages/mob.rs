use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::messages::ServerToClientMessage;
use crate::world::{MobId, ServerMob};

#[derive(Message, Serialize, Deserialize, Debug, Clone)]
pub struct MobUpdateEvent {
    pub id: MobId,
    pub mob: ServerMob,
}

/// The whole state of several mobs as of the server's real-time tick `tick` (`RealtimeTick`,
/// the clock of the `PlayerSnapshot`s), on the reliable channel: a mob that came into the view
/// of the client, or one whose look changed (`MobMotions` carries the rest). A client drops the
/// motions of a mob older than its last state. The ticks are counted from the start of the
/// server, not by its day, which `/time set` moves back.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MobStates {
    pub tick: u64,
    pub mobs: Vec<MobUpdateEvent>,
}

/// Where some mobs the client holds are and how they are turned, as of the server's real-time
/// tick `tick` (`RealtimeTick`), on the unreliable channel of the snapshots
/// (`STC_SNAPSHOT_CHANNEL`): the projectiles at every real-time tick, the other mobs at the
/// world rate, which they move at. The client draws them on the timeline it draws the players
/// on (`RemoteClock::render_tick`), between the motions around it. It may be lost,
/// or come late, after a later one, before the state of a mob that came into view or after the
/// mob left it. Each mob is `MOTION_BYTES` bytes: its id, its position in 1/256 of a block and
/// its rotation in 32 bits (`encode_rotation`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct MobMotions {
    pub tick: u64,
    bytes: Vec<u8>,
}

/// The bytes of one mob in `MobMotions`.
pub const MOTION_BYTES: usize = 16 + 3 * 4 + 4;
/// The most mobs in one `MobMotions`: its message, about 1,100 bytes, fits one packet, so that a
/// lost packet loses these mobs only, and none waits for the slices of another.
pub const MOTIONS_PER_MESSAGE: usize = 34;
/// Positions are sent in this fraction of a block.
const POSITION_STEPS: f32 = 256.0;

impl MobMotions {
    /// The motions of `mobs`, at most `MOTIONS_PER_MESSAGE` (the caller splits them).
    pub fn new(tick: u64, mobs: &[(MobId, Vec3, Quat)]) -> Self {
        let mut bytes = Vec::with_capacity(mobs.len() * MOTION_BYTES);
        for &(id, position, rotation) in mobs {
            bytes.extend_from_slice(&id.to_le_bytes());
            for axis in position.to_array() {
                // saturating: a mob is never millions of blocks away
                bytes.extend_from_slice(&((axis * POSITION_STEPS).round() as i32).to_le_bytes());
            }
            bytes.extend_from_slice(&encode_rotation(rotation).to_le_bytes());
        }
        Self { tick, bytes }
    }

    /// Every mob of the message, its id, position and rotation; a truncated last one is left out.
    pub fn iter(&self) -> impl Iterator<Item = (MobId, Vec3, Quat)> + '_ {
        self.bytes
            .as_chunks::<MOTION_BYTES>()
            .0
            .iter()
            .map(|entry| {
                let word = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap());
                let id = MobId::from_le_bytes(entry[..16].try_into().unwrap());
                let axis = |at: usize| word(at) as i32 as f32 / POSITION_STEPS;
                let position = Vec3::new(axis(16), axis(20), axis(24));
                (id, position, decode_rotation(word(28)))
            })
    }

    pub fn len(&self) -> usize {
        self.bytes.len() / MOTION_BYTES
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where a mob that left the world ended, for a projectile that landed: the real-time tick
/// (`RealtimeTick`) it ended at and the centre of its body there. A client draws it on to there,
/// on the timeline of the others (`RemoteClock::render_tick`), rather than taking it away short
/// of what it hit.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct MobEnd {
    pub tick: u64,
    pub at: Vec3,
}

/// A rotation in 32 bits (`encode_rotation`), about 0.1° off: the way a player looks in its
/// `PlayerMotion`, as the rotation of a mob in `MobMotions`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PackedRotation(pub u32);

impl PackedRotation {
    pub fn of(rotation: Quat) -> Self {
        Self(encode_rotation(rotation))
    }

    pub fn rotation(self) -> Quat {
        decode_rotation(self.0)
    }
}

/// The largest component of a quaternion is left out, the three others kept in 10 bits each:
/// they lie within ±1/√2. Its index takes the 2 top bits. About 0.1° off.
pub fn encode_rotation(rotation: Quat) -> u32 {
    let rotation = rotation.normalize();
    let parts = rotation.to_array();
    let largest = (0..4)
        .max_by(|&a, &b| parts[a].abs().total_cmp(&parts[b].abs()))
        .unwrap_or(3);
    // q and -q are the same rotation: the one whose largest component is positive
    let sign = if parts[largest] < 0.0 { -1.0 } else { 1.0 };
    let mut word = (largest as u32) << 30;
    let mut shift = 20;
    for (index, part) in parts.into_iter().enumerate() {
        if index == largest {
            continue;
        }
        let unit = (part * sign * std::f32::consts::SQRT_2 + 1.0) / 2.0;
        let step = (unit.clamp(0.0, 1.0) * 1023.0).round() as u32;
        word |= step << shift;
        shift -= 10;
    }
    word
}

pub fn decode_rotation(word: u32) -> Quat {
    let largest = (word >> 30) as usize;
    let mut parts = [0.0; 4];
    let mut shift = 20;
    let mut sum = 0.0;
    for (index, part) in parts.iter_mut().enumerate() {
        if index == largest {
            continue;
        }
        let step = (word >> shift) & 1023;
        *part = (step as f32 / 1023.0 * 2.0 - 1.0) / std::f32::consts::SQRT_2;
        sum += *part * *part;
        shift -= 10;
    }
    parts[largest] = (1.0 - sum).max(0.0).sqrt();
    Quat::from_array(parts).normalize()
}

/// For the clients of the tests and tools, which read the mobs one by one: turns `MobStates`
/// and `MobMotions` back into one `MobUpdate` per mob, a motion moving the last state of its mob
/// (one of a mob not held, or older than its state, is dropped).
#[derive(Default)]
pub struct MobUnbatcher {
    mobs: std::collections::HashMap<MobId, (u64, ServerMob)>,
}

impl MobUnbatcher {
    pub fn unbatch(&mut self, message: ServerToClientMessage) -> Vec<ServerToClientMessage> {
        match message {
            ServerToClientMessage::MobStates(states) => states
                .mobs
                .into_iter()
                .map(|update| {
                    self.mobs
                        .insert(update.id, (states.tick, update.mob.clone()));
                    ServerToClientMessage::MobUpdate(update)
                })
                .collect(),
            ServerToClientMessage::MobMotions(motions) => motions
                .iter()
                .filter_map(|(id, position, rotation)| {
                    let (tick, mob) = self.mobs.get_mut(&id)?;
                    if motions.tick <= *tick {
                        return None;
                    }
                    *tick = motions.tick;
                    mob.position = position;
                    mob.rotation = rotation;
                    Some(ServerToClientMessage::MobUpdate(MobUpdateEvent {
                        id,
                        mob: mob.clone(),
                    }))
                })
                .collect(),
            ServerToClientMessage::MobRemoved(id, _)
            | ServerToClientMessage::MobSlain(id)
            | ServerToClientMessage::MobOutOfView(id) => {
                self.mobs.remove(&id);
                vec![message]
            }
            other => vec![other],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motions_come_back_as_sent_within_their_steps() {
        let mobs: Vec<(MobId, Vec3, Quat)> = (0..MOTIONS_PER_MESSAGE as u128)
            .map(|i| {
                let f = i as f32;
                let id = u128::MAX - i * 0x0123_4567_89ab_cdef_0011_2233_4455_6677;
                let position = Vec3::new(f * 37.3 - 600.0, -f * 3.1 + 60.0, 12_345.678 - f);
                let rotation = Quat::from_euler(EulerRot::YXZ, f * 0.37, f * 0.11 - 1.0, f * 0.05);
                (id, position, rotation)
            })
            .collect();
        let motions = MobMotions::new(7, &mobs);
        assert_eq!(motions.len(), mobs.len());
        for ((id, position, rotation), (back_id, back_position, back_rotation)) in
            mobs.iter().zip(motions.iter())
        {
            assert_eq!(*id, back_id);
            assert!(position.distance(back_position) < 0.5 / POSITION_STEPS * 2.0);
            assert!(
                rotation.angle_between(back_rotation) < 0.2_f32.to_radians(),
                "{rotation} came back as {back_rotation}"
            );
        }
    }

    #[test]
    fn a_full_message_of_motions_fits_one_packet() {
        let mobs: Vec<(MobId, Vec3, Quat)> = (0..MOTIONS_PER_MESSAGE as u128)
            .map(|i| {
                let id = 0x0190_0000_0000_0000_0000_0000_0000_0000 + i * 7_919_000_003;
                (
                    id,
                    Vec3::splat(i as f32 * 1.7),
                    Quat::from_rotation_y(i as f32),
                )
            })
            .collect();
        let payload = crate::game_message_to_payload(ServerToClientMessage::MobMotions(
            MobMotions::new(u64::MAX, &mobs),
        ));
        // renet's slice: a message above it is cut into several packets
        assert!(payload.len() <= 1200, "{} bytes", payload.len());
        assert!(payload.len() >= MOTIONS_PER_MESSAGE * MOTION_BYTES / 2);
    }

    #[test]
    fn a_truncated_motion_is_left_out() {
        let mut motions = MobMotions::new(1, &[(5, Vec3::ONE, Quat::IDENTITY)]);
        motions.bytes.extend_from_slice(&[1, 2, 3]);
        assert_eq!(motions.iter().count(), 1);
    }
}
