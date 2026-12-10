//! The jitter buffer of the inputs of each client (`docs/rfcs/netcode-v2.md`, §3).
//!
//! A client simulates its player at the real-time rate and sends one input per fixed step,
//! numbered (`PlayerFrameInput::seq`). They come over the network unevenly: two in a packet, none
//! in the next, a copy of each in the next four packets (`INPUT_REDUNDANCY`). The server queues
//! them by number and takes **exactly one per real-time tick** (`ClientInputQueue::take`): a
//! client that sends more only fills its queue and never moves faster, whatever it sends — the
//! time an input integrates is the fixed step of its number (`shared::fixed_step_ms`), never the
//! client's word.
//!
//! - A copy of an input already taken is dropped without a word.
//! - An input missing at its tick (late, or lost beyond the redundancy) is made up: the last
//!   input's held keys and camera, without its presses (`PRESSES`), its inventory actions nor its
//!   cast, so that the others see the player go on rather than stop and jump. Its number is
//!   taken: the real one, if it comes after all, is dropped, but its presses, its clicks
//!   (`CLICKS`), inventory actions and cast are kept for the next input taken, with the time its
//!   first action was seen at (`remote_tick`, `subtick_frac`), so that no click is lost. At most
//!   `MAX_COAST_TICKS` in a row: a client that stopped sending is left still.
//! - Over `MAX_BUFFERED_INPUTS`, the oldest waiting are skipped (their presses kept), so that a
//!   burst does not hold the player that far behind for long.
//! - The lowest depth of the queue when the ticks of the last `MARGIN_WINDOW_TICKS` took an
//!   input, against `INPUT_BUFFER_TARGET`, goes back to the client in its snapshot
//!   (`OwnMotion::input_buffer_margin`): it runs its fixed clock a little faster or slower until
//!   its inputs arrive just ahead of the ticks that take them even at the lowest. A client at
//!   15 fps sends the 4 steps of a frame at once, and its queue goes from 4 inputs to 1 between
//!   two frames: the depth at one tick or another would tell it all is well, the queue a frame
//!   a little late away from running dry.
//!
//! An unnumbered input (`seq` 0) comes from no real client: the clients of the tests send them.
//! They are taken in the order they came at the pace of the real time: the time they integrate
//! runs at most `UNNUMBERED_LEAD_MS` ahead of the ticks, so they cannot move a player faster than
//! real time either. The inputs the server makes itself (the bots') do not go through a queue.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use shared::messages::{NetworkAction, PlayerFrameInput, PlayerId};
use shared::players::movement::MAX_FRAME_DELTA_MS;
use shared::{fixed_step_ms, REALTIME_TICK_SECS};

/// How many inputs of its client a queue aims to hold when a tick takes one: that one and one
/// more, a tick of cushion against the jitter of the network.
pub const INPUT_BUFFER_TARGET: usize = 2;
/// The most numbered inputs a queue holds: past them, the oldest are skipped. 16 ticks, 267 ms:
/// what a slow client sends at once, the steps of a frame of 100 ms, those of the time it ran
/// over them and as many to catch up (`client::player::sim_clock`, 12 at most), on top of the
/// cushion of the target and of the jitter.
pub const MAX_BUFFERED_INPUTS: usize = 16;
/// The ticks over which a queue's margin is its lowest depth: half a second, a few frames of the
/// slowest client, whose inputs come in bursts of a frame's steps, and a few of its snapshots.
pub const MARGIN_WINDOW_TICKS: usize = 30;
pub use shared::MAX_COAST_TICKS;
/// How far ahead of the ticks the time of a client's unnumbered inputs may run, in ms.
pub const UNNUMBERED_LEAD_MS: f64 = 250.0;
/// The most unnumbered inputs of a client a tick takes.
pub const MAX_UNNUMBERED_PER_TICK: usize = 8;
/// The most unnumbered inputs a queue holds: past them, the oldest are dropped.
pub const MAX_UNNUMBERED_QUEUED: usize = 512;
/// The made-up inputs remembered by number, for the real ones that come late.
const MADE_UP_KEPT: usize = 64;

/// The actions an input carries on the press of a key only, which a made-up input never
/// repeats: the others (`MoveForward`, `JumpOrFlyUp`, `LeftClick`...) tell a key held, whose
/// press the simulation finds itself against the input before.
const PRESSES: [NetworkAction; 2] = [NetworkAction::Glide, NetworkAction::ToggleFlyMode];
/// The buttons whose press a dropped input may carry alone, a click of one step: kept for the
/// next input taken, which holds them one step then (`Salvage`).
const CLICKS: [NetworkAction; 2] = [NetworkAction::LeftClick, NetworkAction::RightClick];

/// An input a tick took from a queue.
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    pub input: PlayerFrameInput,
    /// Whether the server made it up, the client's being missing at its tick.
    pub made_up: bool,
}

/// What the inputs dropped (late, or skipped) carried once: given to the next input taken.
#[derive(Debug, Default)]
struct Salvage {
    presses: HashSet<NetworkAction>,
    inventory_actions: Vec<shared::players::inventory::InventoryAction>,
    cast: Option<shared::players::spells::SpellCast>,
    /// The cell the client predicted an edit in (`PlayerFrameInput::predicted_block`), which the
    /// server restates once the click kept is played.
    predicted_block: Option<bevy::math::IVec3>,
    /// When the first action kept was seen (`PlayerFrameInput::remote_tick`, `subtick_frac`).
    seen: Option<(Option<f64>, u8)>,
}

impl Salvage {
    fn keep(&mut self, input: PlayerFrameInput) {
        let kept = PRESSES
            .into_iter()
            .chain(CLICKS)
            .filter(|press| input.inputs.contains(press));
        let before = self.presses.len();
        self.presses.extend(kept);
        let acts = self.presses.len() > before
            || !input.inventory_actions.is_empty()
            || input.cast.is_some();
        if acts && self.seen.is_none() {
            self.seen = Some((input.remote_tick, input.subtick_frac));
        }
        self.inventory_actions.extend(input.inventory_actions);
        self.cast = self.cast.or(input.cast);
        self.predicted_block = self.predicted_block.or(input.predicted_block);
    }

    /// Gives `input` what was kept, before its own inventory actions; and the time the first
    /// action kept was seen at, unless `input` has an action of its own.
    fn give(&mut self, input: &mut PlayerFrameInput) {
        input.inputs.extend(self.presses.drain());
        if !self.inventory_actions.is_empty() {
            let own = std::mem::take(&mut input.inventory_actions);
            input.inventory_actions = std::mem::take(&mut self.inventory_actions);
            input.inventory_actions.extend(own);
        }
        input.cast = input.cast.or(self.cast.take());
        input.predicted_block = input.predicted_block.or(self.predicted_block.take());
        if let Some((remote_tick, subtick_frac)) = self.seen.take() {
            if input.subtick_frac == 0 {
                input.remote_tick = remote_tick.or(input.remote_tick);
                input.subtick_frac = subtick_frac;
            }
        }
    }
}

/// The inputs of one client waiting for their tick.
#[derive(Debug, Default)]
pub struct ClientInputQueue {
    /// The numbered inputs waiting, by number.
    numbered: BTreeMap<u32, PlayerFrameInput>,
    /// The number of the last input taken, real or made up.
    last_taken: Option<u32>,
    /// The last real input taken, which a made-up one goes on with.
    last_real: Option<PlayerFrameInput>,
    /// The inputs made up in a row.
    coasted: u32,
    /// The numbers of the last inputs made up.
    made_up: BTreeSet<u32>,
    salvage: Salvage,
    /// How many numbered inputs the queue held when each of the last ticks took one (0 for one
    /// made up), the latest last: `MARGIN_WINDOW_TICKS` at most.
    depths: VecDeque<usize>,
    /// The unnumbered inputs waiting, in the order they came.
    unnumbered: VecDeque<PlayerFrameInput>,
    /// How far ahead of the ticks the time of the unnumbered inputs taken runs, in ms.
    lead_ms: f64,
}

impl ClientInputQueue {
    /// Queues `input`, as it came from the client: a numbered one by its number, with the time
    /// of its fixed step, unless it was taken already.
    pub fn push(&mut self, mut input: PlayerFrameInput) {
        if input.seq == 0 {
            input.delta_ms = input.delta_ms.min(MAX_FRAME_DELTA_MS);
            self.unnumbered.push_back(input);
            while self.unnumbered.len() > MAX_UNNUMBERED_QUEUED {
                self.unnumbered.pop_front();
            }
            return;
        }
        let seq = input.seq;
        if self.last_taken.is_some_and(|last| seq <= last) {
            // a copy of one taken, or the real one of a made-up one, come late
            if self.made_up.remove(&seq) {
                self.salvage.keep(input);
            }
            return;
        }
        input.delta_ms = fixed_step_ms(u64::from(seq));
        self.numbered.entry(seq).or_insert(input);
        while self.numbered.len() > MAX_BUFFERED_INPUTS {
            let Some((skipped, input)) = self.numbered.pop_first() else {
                break;
            };
            self.salvage.keep(input);
            self.last_taken = Some(skipped);
        }
    }

    /// The inputs of this tick: the next numbered one (or one made up), and the unnumbered ones
    /// whose time has come.
    pub fn take(&mut self) -> Vec<Taken> {
        let mut taken = Vec::new();
        if let Some(numbered) = self.take_numbered() {
            taken.push(numbered);
        }
        self.lead_ms = (self.lead_ms - REALTIME_TICK_SECS * 1000.0).max(0.0);
        while taken.len() < MAX_UNNUMBERED_PER_TICK {
            let Some(input) = self.unnumbered.front() else {
                break;
            };
            let delta = input.delta_ms as f64;
            if self.lead_ms > 0.0 && self.lead_ms + delta > UNNUMBERED_LEAD_MS {
                break;
            }
            self.lead_ms += delta;
            let input = self.unnumbered.pop_front().expect("looked at");
            taken.push(Taken {
                input,
                made_up: false,
            });
        }
        taken
    }

    fn take_numbered(&mut self) -> Option<Taken> {
        let depth = self.numbered.len();
        let expected = match self.last_taken {
            Some(last) => last.wrapping_add(1),
            None => *self.numbered.keys().next()?,
        };
        if let Some(input) = self.numbered.remove(&expected) {
            self.note_depth(depth);
            return Some(self.take_real(input));
        }
        self.note_depth(0);
        if let Some(last) = self
            .last_real
            .as_ref()
            .filter(|_| self.coasted < MAX_COAST_TICKS)
        {
            self.coasted += 1;
            let mut input = last.clone();
            input.seq = expected;
            input.delta_ms = fixed_step_ms(u64::from(expected));
            input.time_ms = last.time_ms + u64::from(self.coasted) * input.delta_ms;
            input.remote_tick = last.remote_tick.map(|tick| tick + f64::from(self.coasted));
            input.sim_tick = last.sim_tick.map(|tick| tick + u64::from(self.coasted));
            self.last_taken = Some(expected);
            self.made_up.insert(expected);
            while self.made_up.len() > MADE_UP_KEPT {
                self.made_up.pop_first();
            }
            return Some(Taken {
                input,
                made_up: true,
            });
        }
        // Stopped too long, or never started: the client goes on from its first input waiting
        let (_, input) = self.numbered.pop_first()?;
        *self.depths.back_mut().expect("noted") = depth;
        Some(self.take_real(input))
    }

    fn note_depth(&mut self, depth: usize) {
        if self.depths.len() == MARGIN_WINDOW_TICKS {
            self.depths.pop_front();
        }
        self.depths.push_back(depth);
    }

    fn take_real(&mut self, mut input: PlayerFrameInput) -> Taken {
        self.salvage.give(&mut input);
        self.last_taken = Some(input.seq);
        self.coasted = 0;
        let mut held = input.clone();
        held.inputs.retain(|action| !PRESSES.contains(action));
        held.inventory_actions.clear();
        held.cast = None;
        held.subtick_frac = 0;
        held.predicted_block = None;
        self.last_real = Some(held);
        Taken {
            input,
            made_up: false,
        }
    }

    /// The fewest numbered inputs the queue held when the ticks of the last `MARGIN_WINDOW_TICKS`
    /// took one, against the depth it aims at: what the client's clock follows
    /// (`OwnMotion::input_buffer_margin`). Negative when the input of one of those ticks was
    /// missing.
    pub fn margin(&self) -> i8 {
        let lowest = self.depths.iter().min().copied().unwrap_or(0);
        (lowest as i64 - INPUT_BUFFER_TARGET as i64).clamp(i8::MIN as i64, i8::MAX as i64) as i8
    }

    /// The inputs made up since the last real one taken (`OwnMotion::inputs_made_up`).
    pub fn made_up_in_a_row(&self) -> u8 {
        self.coasted.min(u32::from(u8::MAX)) as u8
    }

    /// The numbered inputs waiting.
    pub fn len(&self) -> usize {
        self.numbered.len()
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.numbered.is_empty() && self.unnumbered.is_empty()
    }
}

/// The queue of the inputs of each client, filled as its messages are read
/// (`dispatcher::handle_client_messages_system`) and emptied one input a tick by the simulation
/// (`simulation::handle_player_inputs_system`).
#[derive(Resource, Default, Debug)]
pub struct InputQueues(pub HashMap<PlayerId, ClientInputQueue>);

impl InputQueues {
    /// Queues the inputs of a message of the client `id`.
    pub fn push(&mut self, id: PlayerId, inputs: impl IntoIterator<Item = PlayerFrameInput>) {
        let queue = self.0.entry(id).or_default();
        for input in inputs {
            queue.push(input);
        }
    }

    /// The margin of the queue of the client `id` (`ClientInputQueue::margin`), 0 without one.
    pub fn margin(&self, id: PlayerId) -> i8 {
        self.0.get(&id).map_or(0, ClientInputQueue::margin)
    }

    /// The inputs of the client `id` made up in a row (`ClientInputQueue::made_up_in_a_row`),
    /// 0 without a queue.
    pub fn made_up_in_a_row(&self, id: PlayerId) -> u8 {
        self.0
            .get(&id)
            .map_or(0, ClientInputQueue::made_up_in_a_row)
    }

    /// The numbered inputs of the client `id` waiting.
    pub fn queued(&self, id: PlayerId) -> usize {
        self.0.get(&id).map_or(0, ClientInputQueue::len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::inventory::InventoryAction;

    fn numbered(seq: u32) -> PlayerFrameInput {
        PlayerFrameInput {
            seq,
            time_ms: u64::from(seq) * 16,
            delta_ms: 16,
            inputs: [NetworkAction::MoveForward].into(),
            ..Default::default()
        }
    }

    fn seqs(taken: &[Taken]) -> Vec<(u32, bool)> {
        taken.iter().map(|t| (t.input.seq, t.made_up)).collect()
    }

    #[test]
    fn the_first_input_is_taken_at_once_and_then_one_per_tick() {
        let mut queue = ClientInputQueue::default();
        queue.push(numbered(5));
        assert_eq!(seqs(&queue.take()), [(5, false)]);
        queue.push(numbered(6));
        queue.push(numbered(7));
        queue.push(numbered(8));
        assert_eq!(seqs(&queue.take()), [(6, false)]);
        assert_eq!(seqs(&queue.take()), [(7, false)]);
        assert_eq!(seqs(&queue.take()), [(8, false)]);
    }

    /// The packets of a client sending one input a tick come 0, 2, 1, 0, 2... at a time: with
    /// the cushion of the target depth, every tick takes exactly one real input, in order.
    #[test]
    fn under_jitter_every_tick_takes_exactly_one_input_in_order() {
        let mut queue = ClientInputQueue::default();
        let mut next = 1;
        // the client runs a tick ahead, as its clock settles
        queue.push(numbered(next));
        next += 1;
        let arrivals = [1, 0, 2, 1, 1, 0, 2, 0, 2, 1, 1, 1, 0, 3, 0, 1, 1, 2, 0, 1];
        let mut taken = Vec::new();
        for arriving in arrivals.into_iter().cycle().take(600) {
            for _ in 0..arriving {
                // each packet carries the last ones again
                for seq in next.saturating_sub(4).max(1)..=next {
                    queue.push(numbered(seq));
                }
                next += 1;
            }
            let tick = queue.take();
            assert_eq!(tick.len(), 1, "one input every tick, never 0 then 2");
            assert!(!tick[0].made_up, "made up at {}", tick[0].input.seq);
            taken.push(tick[0].input.seq);
        }
        assert!(taken.windows(2).all(|pair| pair[1] == pair[0] + 1));
    }

    #[test]
    fn the_copies_of_an_input_are_taken_once() {
        let mut queue = ClientInputQueue::default();
        for seq in [1, 2, 1, 2, 3, 2, 3, 1] {
            queue.push(numbered(seq));
        }
        let taken: Vec<_> = (0..3).flat_map(|_| seqs(&queue.take())).collect();
        assert_eq!(taken, [(1, false), (2, false), (3, false)]);
        queue.push(numbered(2));
        queue.push(numbered(3));
        assert!(queue.is_empty());
    }

    /// A client sending 200 inputs at once (a speed hack, or a burst) moves one fixed step a tick,
    /// whatever time its inputs claim: no faster than real time.
    #[test]
    fn a_flood_of_inputs_moves_no_faster_than_one_step_a_tick() {
        let mut queue = ClientInputQueue::default();
        for seq in 1..=200 {
            queue.push(PlayerFrameInput {
                delta_ms: 100,
                ..numbered(seq)
            });
        }
        assert_eq!(queue.len(), MAX_BUFFERED_INPUTS);
        let mut simulated_ms = 0;
        for tick in 1..=200u64 {
            let taken = queue.take();
            assert!(taken.len() <= 1);
            simulated_ms += taken.iter().map(|t| t.input.delta_ms).sum::<u64>();
            let real_ms = (tick as f64 * REALTIME_TICK_SECS * 1000.0).ceil() as u64;
            assert!(
                simulated_ms <= real_ms + 1,
                "{simulated_ms} ms in {real_ms}"
            );
        }
        // what was over the cap was skipped, never simulated later
        assert!(queue.take().is_empty());
    }

    #[test]
    fn the_time_of_a_numbered_input_is_its_fixed_step_not_the_clients_word() {
        let mut queue = ClientInputQueue::default();
        for seq in 1..=3 {
            queue.push(PlayerFrameInput {
                delta_ms: 1000,
                ..numbered(seq)
            });
        }
        let deltas: Vec<u64> = (0..3)
            .flat_map(|_| queue.take())
            .map(|t| t.input.delta_ms)
            .collect();
        assert_eq!(deltas, [17, 17, 16]);
    }

    #[test]
    fn a_missing_input_is_made_up_from_the_held_keys_and_its_presses_come_with_the_next() {
        let mut queue = ClientInputQueue::default();
        queue.push(PlayerFrameInput {
            inputs: [
                NetworkAction::MoveForward,
                NetworkAction::JumpOrFlyUp,
                NetworkAction::Glide,
            ]
            .into(),
            inventory_actions: vec![InventoryAction::Close],
            ..numbered(1)
        });
        assert_eq!(seqs(&queue.take()), [(1, false)]);
        // 2 is late
        let made_up = queue.take();
        assert_eq!(seqs(&made_up), [(2, true)]);
        let input = &made_up[0].input;
        assert_eq!(
            input.inputs,
            [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp].into()
        );
        assert!(input.inventory_actions.is_empty());
        assert_eq!(input.delta_ms, fixed_step_ms(2));
        assert_eq!(queue.margin(), -(INPUT_BUFFER_TARGET as i8));
        // it comes, late: dropped, but its press and its inventory action are kept
        queue.push(PlayerFrameInput {
            inputs: [NetworkAction::MoveForward, NetworkAction::ToggleFlyMode].into(),
            inventory_actions: vec![InventoryAction::Close],
            ..numbered(2)
        });
        queue.push(numbered(3));
        // a copy of it again changes nothing
        queue.push(PlayerFrameInput {
            inputs: [NetworkAction::Glide].into(),
            ..numbered(2)
        });
        let next = queue.take();
        assert_eq!(seqs(&next), [(3, false)]);
        assert!(next[0].input.is_pressed(NetworkAction::ToggleFlyMode));
        assert!(!next[0].input.is_pressed(NetworkAction::Glide));
        assert_eq!(next[0].input.inventory_actions, [InventoryAction::Close]);
    }

    /// A click in an input made up for, come late, is not lost: the next input taken clicks,
    /// judged at the time the late one was seen.
    #[test]
    fn a_click_of_an_input_made_up_for_comes_with_the_next_seen_when_it_was() {
        let mut queue = ClientInputQueue::default();
        queue.push(numbered(1));
        queue.take();
        assert!(queue.take()[0].made_up);
        queue.push(PlayerFrameInput {
            inputs: [NetworkAction::LeftClick].into(),
            remote_tick: Some(40.5),
            subtick_frac: 128,
            ..numbered(2)
        });
        queue.push(PlayerFrameInput {
            remote_tick: Some(42.0),
            ..numbered(3)
        });
        let next = queue.take();
        assert_eq!(seqs(&next), [(3, false)]);
        let input = &next[0].input;
        assert!(input.is_pressed(NetworkAction::LeftClick));
        assert_eq!((input.remote_tick, input.subtick_frac), (Some(40.5), 128));
    }

    /// An input made up for one missing is simulated at the tick its client would have
    /// simulated it at: the movers push the player there as the client predicted.
    #[test]
    fn an_input_made_up_is_simulated_at_the_tick_after_the_last_ones() {
        let mut queue = ClientInputQueue::default();
        queue.push(PlayerFrameInput {
            sim_tick: Some(500),
            ..numbered(1)
        });
        queue.take();
        let made_up: Vec<_> = (0..3).flat_map(|_| queue.take()).collect();
        assert!(made_up.iter().all(|t| t.made_up));
        let ticks: Vec<_> = made_up.iter().map(|t| t.input.sim_tick).collect();
        assert_eq!(ticks, [Some(501), Some(502), Some(503)]);
    }

    #[test]
    fn a_client_that_stopped_is_left_still_then_goes_on_from_its_first_input() {
        let mut queue = ClientInputQueue::default();
        queue.push(numbered(1));
        queue.take();
        let made_up: Vec<_> = (0..10).flat_map(|_| queue.take()).collect();
        assert_eq!(made_up.len() as u32, MAX_COAST_TICKS);
        assert!(made_up.iter().all(|t| t.made_up));
        // its next inputs: those whose numbers were made up are dropped
        for seq in 2..=8 {
            queue.push(numbered(seq));
        }
        let taken: Vec<_> = (0..4).flat_map(|_| seqs(&queue.take())).collect();
        assert_eq!(taken, [(5, false), (6, false), (7, false), (8, false)]);
        // after a longer gap in the numbers, it goes on from the first one waiting
        for _ in 0..10 {
            queue.take();
        }
        queue.push(numbered(40));
        queue.push(numbered(41));
        let taken: Vec<_> = (0..2).flat_map(|_| seqs(&queue.take())).collect();
        assert_eq!(taken, [(40, false), (41, false)]);
    }

    #[test]
    fn the_margin_is_the_depth_against_the_target() {
        let mut queue = ClientInputQueue::default();
        for seq in 1..=4 {
            queue.push(numbered(seq));
        }
        // 4 inputs waited for the tick, 2 more than the target, then 3, 2, 1
        for margin in [2, 1, 0, -1] {
            queue.take();
            assert_eq!(queue.margin(), margin);
        }
        assert_eq!(queue.made_up_in_a_row(), 0);
        // and none: the tick's input was made up
        assert!(queue.take()[0].made_up);
        assert_eq!(queue.margin(), -(INPUT_BUFFER_TARGET as i8));
        queue.take();
        assert_eq!(queue.made_up_in_a_row(), 2);
        // until a real one is taken
        queue.push(numbered(7));
        queue.take();
        assert_eq!(queue.made_up_in_a_row(), 0);
    }

    /// A client at 15 fps sends the 4 steps of each frame at once: its queue goes from 4 to 1
    /// between two frames, and the margin tells the lowest, whichever tick the snapshot leaves
    /// at, so that its clock runs ahead until a frame a little late leaves an input waiting.
    #[test]
    fn the_margin_is_the_lowest_depth_of_the_last_ticks() {
        let mut queue = ClientInputQueue::default();
        let mut next = 1;
        let mut margins = Vec::new();
        for _ in 0..20 {
            for _ in 0..4 {
                queue.push(numbered(next));
                next += 1;
            }
            for _ in 0..4 {
                assert!(!queue.take()[0].made_up);
                margins.push(queue.margin());
            }
        }
        // 4, 3, 2 and 1 waited for the ticks of each frame: a margin of -1 at each of them,
        // after the first frame
        assert!(
            margins[4..].iter().all(|&margin| margin == -1),
            "{margins:?}"
        );
        // a queue that keeps a cushion of 2 at the lowest has a margin of 0, once the window has
        // gone by
        queue.push(numbered(next));
        next += 1;
        for _ in 0..MARGIN_WINDOW_TICKS / 4 + 1 {
            for _ in 0..4 {
                queue.push(numbered(next));
                next += 1;
            }
            for _ in 0..4 {
                queue.take();
            }
        }
        assert_eq!(queue.margin(), 0);
    }

    #[test]
    fn unnumbered_inputs_run_no_faster_than_real_time() {
        let mut queue = ClientInputQueue::default();
        for time_ms in 1..=40 {
            queue.push(PlayerFrameInput {
                time_ms,
                delta_ms: 100,
                ..Default::default()
            });
        }
        // the first ones at once, up to the lead
        assert_eq!(queue.take().len(), 2);
        let mut simulated_ms = 200.0;
        for tick in 2..=300 {
            simulated_ms += queue
                .take()
                .iter()
                .map(|t| t.input.delta_ms as f64)
                .sum::<f64>();
            let real_ms = tick as f64 * REALTIME_TICK_SECS * 1000.0;
            assert!(
                simulated_ms <= real_ms + UNNUMBERED_LEAD_MS,
                "{simulated_ms} in {real_ms}"
            );
        }
        assert_eq!(simulated_ms, 4000.0, "all of them in the end");
        // a client claiming more than a frame is held to `MAX_FRAME_DELTA_MS`
        queue.push(PlayerFrameInput {
            delta_ms: 10_000,
            ..Default::default()
        });
        assert_eq!(queue.take()[0].input.delta_ms, MAX_FRAME_DELTA_MS);
    }
}
