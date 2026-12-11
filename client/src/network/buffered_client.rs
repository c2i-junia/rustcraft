use bevy::{platform::collections::HashSet, prelude::*};
use shared::{
    messages::{NetworkAction, PlayerFrameInput},
    players::{MovementState, ViewMode},
    world::movers::expected_sim_tick,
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

    /// Learns that the server simulated the input `seq` at its real-time tick `tick`, `sent`
    /// being the inputs sent and not acknowledged before. When it did not take the input's
    /// stamp, the next inputs are stamped from its tick, a tick a number, as the server takes
    /// them one a tick; those queued and not sent yet are stamped again, and those sent since
    /// are refused as well, which the client predicts again at the server's tick
    /// (`expected_tick`). Returns whether it did not take it. An input stamped before and taken
    /// changes nothing, so that the stamps settle rather than swing.
    pub fn note_ack(&mut self, seq: u32, tick: u64, sent: &[PlayerFrameInput]) -> bool {
        let stamped = sent
            .iter()
            .find(|input| input.seq == seq)
            .and_then(|input| input.sim_tick);
        if seq == 0 || tick == 0 || stamped == Some(tick) {
            return false;
        }
        self.sim_offset = Some(tick as i64 - i64::from(seq));
        for input in &mut self.buffer {
            input.sim_tick = expected_tick(self.sim_offset, input);
        }
        true
    }

    /// The real-time tick of the server, less its number, that the inputs are simulated at
    /// since the last stamp it did not take (`note_ack`).
    pub fn sim_offset(&self) -> Option<i64> {
        self.sim_offset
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

/// The tick the server simulates `input` at, as sent, with what the client knows of where its
/// inputs fall (`PlayerTickInputsBuffer::sim_offset`): its stamp if the server takes it, else
/// the tick of its number by the last stamp refused (`expected_sim_tick`).
pub fn expected_tick(sim_offset: Option<i64>, input: &PlayerFrameInput) -> Option<u64> {
    let now = sim_offset.and_then(|offset| u64::try_from(i64::from(input.seq) + offset).ok());
    expected_sim_tick(input.sim_tick, now)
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
            deck_frame: None,
            flight: None,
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
    use shared::world::movers::MAX_SIM_TICK_DRIFT;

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
        let stamped = |seq: u32, tick: u64| PlayerFrameInput {
            seq,
            sim_tick: Some(tick),
            ..Default::default()
        };
        inputs.note_ack(5, 105, &[]);
        assert_eq!(inputs.sim_tick(6), Some(106));
        // refused: the server's tick wins
        inputs.note_ack(6, 110, &[stamped(6, 106)]);
        assert_eq!(inputs.sim_tick(7), Some(111));
        // an input stamped before, taken late: nothing changes
        inputs.note_ack(7, 107, &[stamped(7, 107)]);
        assert_eq!(inputs.sim_tick(8), Some(112));
        // the inputs the server makes up are a tick a number after the last
        inputs.queue(PlayerFrameInput {
            sim_tick: inputs.sim_tick(inputs.next_seq()),
            ..Default::default()
        });
        let made_up = inputs.made_up_after_last(2).unwrap();
        assert_eq!(made_up.sim_tick, inputs.sim_tick(inputs.last_seq + 2));
    }

    /// The inputs sent before the client learned that the server refused a stamp are refused
    /// too, and simulated at the server's tick: the client predicts them there, else it
    /// corrects each of them in turn in a push (`server/tests/movers.rs`). Those not sent yet
    /// go with a stamp the server takes.
    #[test]
    fn the_inputs_in_flight_are_predicted_at_the_tick_of_a_refusal() {
        let mut inputs = PlayerTickInputsBuffer::default();
        inputs.note_ack(1, 101, &[]);
        let sent: Vec<_> = (2..=4)
            .map(|seq| PlayerFrameInput {
                seq,
                sim_tick: inputs.sim_tick(seq),
                ..Default::default()
            })
            .collect();
        inputs.last_seq = 4;
        inputs.queue(PlayerFrameInput {
            sim_tick: inputs.sim_tick(5),
            ..Default::default()
        });
        assert!(!inputs.note_ack(2, 102, &sent), "taken where it said");
        // refused, the server's queue grown by more than the window
        let late = MAX_SIM_TICK_DRIFT + 2;
        assert!(inputs.note_ack(3, 103 + late, &sent));
        let offset = inputs.sim_offset();
        assert_eq!(sent[2].sim_tick, Some(104), "sent as it was");
        assert_eq!(expected_tick(offset, &sent[2]), Some(104 + late));
        assert_eq!(inputs.buffer[0].sim_tick, Some(105 + late), "not sent yet");
        // the server's queue shrinks back a little: the next inputs refused, it takes them
        // later than first said, but not where the last refusal put them
        assert!(inputs.note_ack(4, 104 + late - 2, &sent));
        assert_eq!(
            expected_tick(inputs.sim_offset(), &inputs.buffer[0]),
            Some(105 + late),
            "a stamp within the window of the server's tick is taken"
        );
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
