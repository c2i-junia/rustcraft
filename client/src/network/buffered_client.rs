use bevy::{platform::collections::HashSet, prelude::*};
use shared::{
    messages::{NetworkAction, PlayerFrameInput},
    players::{MovementState, ViewMode},
};

#[derive(Debug, Default, Resource)]
pub struct PlayerTickInputsBuffer {
    pub buffer: Vec<PlayerFrameInput>,
    /// The number of the last input queued (`PlayerFrameInput::seq`). It only grows, from one
    /// session to the next too: no server takes a new input for one it simulated.
    pub last_seq: u32,
    /// The last input queued, which the server repeats for an input missing at its tick
    /// (`made_up_after_last`).
    last: Option<PlayerFrameInput>,
    /// The real-time tick of the server an input is simulated at, less its number: the last
    /// acknowledged input's (`OwnMotion::last_ack_tick`). Unknown until the first one.
    sim_offset: Option<i64>,
}

impl PlayerTickInputsBuffer {
    /// The number the next input queued takes.
    pub fn next_seq(&self) -> u32 {
        self.last_seq.wrapping_add(1).max(1)
    }

    /// Queues `input` for the server, numbered after the one before.
    pub fn queue(&mut self, mut input: PlayerFrameInput) {
        self.last_seq = self.next_seq();
        input.seq = self.last_seq;
        self.last = Some(input.clone());
        self.buffer.push(input);
    }

    /// Forgets the inputs of a session that ended; the numbers go on.
    pub fn end_session(&mut self) {
        self.buffer.clear();
        self.last = None;
        self.sim_offset = None;
    }

    /// Learns that the server simulated the input `seq`, stamped `stamped`, at its real-time
    /// tick `tick`: when it did not take the stamp, the next inputs are stamped from its tick, a
    /// tick a number, as the server takes them one a tick. An input stamped before and taken
    /// changes nothing, so that the stamps settle rather than swing.
    pub fn note_ack(&mut self, seq: u32, tick: u64, stamped: Option<u64>) {
        if seq != 0 && tick != 0 && stamped != Some(tick) {
            self.sim_offset = Some(tick as i64 - i64::from(seq));
        }
    }

    /// The real-time tick of the server the input `seq` is simulated at
    /// (`PlayerFrameInput::sim_tick`), where the movers stand for it; unknown until an input was
    /// acknowledged.
    pub fn sim_tick(&self, seq: u32) -> Option<u64> {
        let tick = i64::from(seq) + self.sim_offset?;
        u64::try_from(tick).ok()
    }

    /// The input the server makes up for the `step`-th after the last one queued, from 1, when
    /// it is missing at its tick (`server::network::input_queue`): the last one's held keys and
    /// camera, without what it did once (the presses of `Glide` and `ToggleFlyMode`, its
    /// inventory actions, its cast, the moment of its action, the cell it predicted an edit
    /// in), its time in the frame of the others a tick later each. None before the first one.
    pub fn made_up_after_last(&self, step: u32) -> Option<PlayerFrameInput> {
        let mut input = self.last.clone()?;
        input.inputs.retain(|action| {
            !matches!(action, NetworkAction::Glide | NetworkAction::ToggleFlyMode)
        });
        input.inventory_actions.clear();
        input.cast = None;
        input.subtick_frac = 0;
        input.predicted_block = None;
        input.consumed.clear();
        input.predicted_place_wait = None;
        input.remote_tick = input.remote_tick.map(|tick| tick + f64::from(step));
        input.sim_tick = input.sim_tick.map(|tick| tick + u64::from(step));
        Some(input)
    }
}

#[derive(Resource, Default)]
pub struct CurrentFrameInputs(pub PlayerFrameInput);

pub trait CurrentFrameInputsExt {
    fn reset(&mut self, time: u64, delta: u64);
}

impl CurrentFrameInputsExt for CurrentFrameInputs {
    /// Starts the frame's input, `new_delta` the ms of the fixed steps the frame runs (0 for
    /// none). The inventory actions of a frame that was not queued for the server, because it
    /// was not simulated, are kept for this one: a click is never lost.
    fn reset(&mut self, new_time: u64, new_delta: u64) {
        let pending_actions = std::mem::take(&mut self.0.inventory_actions);
        self.0 = PlayerFrameInput {
            seq: 0,
            time_ms: new_time,
            delta_ms: new_delta,
            inputs: HashSet::default(),
            camera: Transform::default(),
            predicted: MovementState::default(),
            hotbar_slot: 0,
            view_mode: ViewMode::default(),
            inventory_actions: pending_actions,
            cast: None,
            remote_tick: None,
            sim_tick: None,
            subtick_frac: 0,
            interpolation_ms: 0,
            predicted_block: None,
            consumed: Vec::new(),
            predicted_place_wait: None,
        };
    }
}

// Represents the synchronized time of the client
// Currently, this is just the UNIX timestamp in milliseconds, assumed to be the same on the server and client
// A NTP-like system could be implemented in the future
#[derive(Resource)]
pub struct SyncTime {
    pub last_time_ms: u64,
    pub curr_time_ms: u64,
}

impl Default for SyncTime {
    fn default() -> Self {
        let current_time_ms = shared::utils::unix_time_ms();

        Self {
            last_time_ms: current_time_ms,
            curr_time_ms: current_time_ms,
        }
    }
}

pub trait SyncTimeExt {
    fn advance(&mut self);
}

impl SyncTimeExt for SyncTime {
    fn advance(&mut self) {
        self.last_time_ms = self.curr_time_ms;
        self.curr_time_ms = shared::utils::unix_time_ms();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stamps of the inputs follow the server's tick when it refused one, and stay put when
    /// it takes one stamped before a change: else they swing from one end of the window to the
    /// other under jitter, and every push of a mover is corrected.
    #[test]
    fn the_stamps_follow_the_server_only_when_it_refused_one() {
        let mut inputs = PlayerTickInputsBuffer::default();
        assert_eq!(
            inputs.sim_tick(5),
            None,
            "unknown before an acknowledgement"
        );
        inputs.note_ack(5, 105, None);
        assert_eq!(inputs.sim_tick(6), Some(106));
        // refused: the server's tick wins
        inputs.note_ack(6, 110, Some(106));
        assert_eq!(inputs.sim_tick(7), Some(111));
        // an input stamped before, taken late: nothing changes
        inputs.note_ack(7, 107, Some(107));
        assert_eq!(inputs.sim_tick(8), Some(112));
        // the inputs the server makes up are a tick a number after the last
        inputs.queue(PlayerFrameInput {
            sim_tick: inputs.sim_tick(inputs.next_seq()),
            ..Default::default()
        });
        let made_up = inputs.made_up_after_last(2).unwrap();
        assert_eq!(made_up.sim_tick, inputs.sim_tick(inputs.last_seq + 2));
    }

    #[test]
    fn reset_keeps_the_inventory_actions_no_frame_has_queued() {
        use shared::players::inventory::InventoryAction;

        let mut frame = CurrentFrameInputs::default();
        frame.0.inventory_actions.push(InventoryAction::Close);

        frame.reset(2_000, 0);

        assert_eq!(frame.0.time_ms, 2_000);
        assert_eq!(frame.0.inventory_actions, [InventoryAction::Close]);
    }
}
