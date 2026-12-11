//! The hands of the player the agent acts as (`act`): what a player does with its inputs, done
//! for it. The steps of an `act` are merged into the inputs of the player as its client sends
//! them, before the server simulates them (`Hands::lend`), so that they go through the rules of
//! the player's own: the actions of its open inventory, its buttons aimed at a block or a mob,
//! its keys. The camera a step aims with is the server's only: the view of the player does not
//! turn.
//!
//! Each input takes one part of a step at most: first its inventory actions, as many as an
//! input carries, then its buttons and keys, held `hold` seconds. An `act` is answered at the
//! first input of the player after its last step, once the server simulated that step.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::Transform;
use serde::Deserialize;
use shared::messages::{NetworkAction, PlayerFrameInput, PlayerId};
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::players::inventory::InventoryAction;
use shared::players::{Player, ViewMode};
use shared::world::raycast::raycast;
use shared::world::{ChunkMap, MobId, ServerMob};
use shared::{HOTBAR_SLOTS, MAX_INVENTORY_ACTIONS_PER_INPUT, REALTIME_TICKS_PER_SECOND};

/// The most steps of an `act`.
pub const MAX_STEPS: usize = 32;
/// The most inventory actions of a step.
pub const MAX_STEP_ACTIONS: usize = 64;
/// The longest a step holds its buttons and keys, in seconds.
pub const MAX_HOLD_SECS: f32 = 10.0;
/// How far from the eyes of the player a block or a mob may be aimed at, past the reach of its
/// hand (`INTERACTION_DISTANCE`) by the half of a block's diagonal.
pub const AIM_REACH: f32 = INTERACTION_DISTANCE + 1.0;
/// How long an `act` waits for an input of its player before it gives up: a game that sends
/// none is paused or gone.
pub const STALL: Duration = Duration::from_secs(15);

/// A step of an `act`: inventory actions, then buttons and keys held, aimed at a block, a mob
/// or a way.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Actions of the open inventory, as the game sends them: `{"QuickMoveSlot": 3}`,
    /// `{"SwapWithHotbar": {"slot": 12, "hotbar": 0}}`, `"Close"`.
    #[serde(default)]
    pub inventory: Vec<InventoryAction>,
    /// The hotbar slot in hand while the step holds.
    #[serde(default)]
    pub hotbar: Option<u32>,
    /// The button pressed: `use` (right) or `hit` (left).
    #[serde(default)]
    pub click: Option<Click>,
    /// The block aimed at.
    #[serde(default)]
    pub block: Option<[i32; 3]>,
    /// The face of `block` aimed at; the face towards the player when none.
    #[serde(default)]
    pub face: Option<Face>,
    /// The mob aimed at, by its id (`here`).
    #[serde(default)]
    pub mob: Option<String>,
    /// The way looked along.
    #[serde(default)]
    pub look: Option<[f32; 3]>,
    /// The keys held.
    #[serde(default)]
    pub keys: Vec<Key>,
    /// How long the buttons and keys are held, in seconds: a single tick when 0.
    #[serde(default)]
    pub hold: f32,
}

/// A button of the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Click {
    /// The right button: place, use, eat, open, ride.
    Use,
    /// The left button: break, strike.
    Hit,
}

/// A face of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    Up,
    Down,
    North,
    South,
    East,
    West,
}

impl Face {
    fn normal(self) -> IVec3 {
        match self {
            Self::Up => IVec3::Y,
            Self::Down => IVec3::NEG_Y,
            Self::North => IVec3::NEG_Z,
            Self::South => IVec3::Z,
            Self::East => IVec3::X,
            Self::West => IVec3::NEG_X,
        }
    }
}

/// A key of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sneak,
    Sprint,
    ToggleFly,
    Glide,
    UseAccessory,
    Slide,
    ToggleDampeners,
}

impl Key {
    fn action(self) -> NetworkAction {
        match self {
            Self::Forward => NetworkAction::MoveForward,
            Self::Back => NetworkAction::MoveBackward,
            Self::Left => NetworkAction::MoveLeft,
            Self::Right => NetworkAction::MoveRight,
            Self::Jump => NetworkAction::JumpOrFlyUp,
            Self::Sneak => NetworkAction::SneakOrFlyDown,
            Self::Sprint => NetworkAction::Sprint,
            Self::ToggleFly => NetworkAction::ToggleFlyMode,
            Self::Glide => NetworkAction::Glide,
            Self::UseAccessory => NetworkAction::UseAccessory,
            Self::Slide => NetworkAction::SlideOrRoll,
            Self::ToggleDampeners => NetworkAction::ToggleDampeners,
        }
    }
}

impl Step {
    /// Whether the step presses a button or a key, or aims: what it holds after its inventory
    /// actions.
    fn holds(&self) -> bool {
        self.click.is_some()
            || !self.keys.is_empty()
            || self.block.is_some()
            || self.mob.is_some()
            || self.look.is_some()
    }

    /// The inputs its hold lasts: one at least.
    fn ticks(&self) -> u32 {
        (self.hold * REALTIME_TICKS_PER_SECOND as f32)
            .round()
            .max(1.0) as u32
    }

    /// Why the step cannot be done by `player` among `mobs`, if it cannot.
    pub fn check(&self, player: &Player, mobs: &HashMap<MobId, ServerMob>) -> Result<(), String> {
        if !self.holds() && self.inventory.is_empty() && self.hotbar.is_none() {
            return Err("a step does nothing: give it inventory actions, a click or keys".into());
        }
        if self.inventory.len() > MAX_STEP_ACTIONS {
            return Err(format!(
                "{} inventory actions: a step takes at most {MAX_STEP_ACTIONS}",
                self.inventory.len()
            ));
        }
        let aims = [
            self.block.is_some(),
            self.mob.is_some(),
            self.look.is_some(),
        ];
        if aims.into_iter().filter(|aims| *aims).count() > 1 {
            return Err("a step aims at one of a block, a mob or a look".into());
        }
        if self.face.is_some() && self.block.is_none() {
            return Err("a face is that of the block aimed at: give the block".into());
        }
        if self.hotbar.is_some_and(|slot| slot >= HOTBAR_SLOTS) {
            return Err(format!(
                "the hotbar has the slots 0 to {}",
                HOTBAR_SLOTS - 1
            ));
        }
        if !(0.0..=MAX_HOLD_SECS).contains(&self.hold) {
            return Err(format!("a step holds 0 to {MAX_HOLD_SECS} seconds"));
        }
        let eyes = player.standing_eyes();
        if let Some(cell) = self.block {
            let distance = eyes.distance(centre(IVec3::from_array(cell)));
            if distance > AIM_REACH {
                return Err(format!(
                    "the block {cell:?} is {distance:.1} blocks from the eyes of the player, \
                     whose hand reaches {INTERACTION_DISTANCE}: bring the player nearer first \
                     (/tp)"
                ));
            }
        }
        if let Some(id) = &self.mob {
            let mob = mob_of(mobs, id)?;
            let distance = eyes.distance(mob.position);
            if distance > AIM_REACH {
                return Err(format!(
                    "the mob {id} is {distance:.1} blocks from the eyes of the player, whose \
                     hand reaches {INTERACTION_DISTANCE}: bring the player nearer first (/tp)"
                ));
            }
        }
        Ok(())
    }
}

fn centre(cell: IVec3) -> Vec3 {
    cell.as_vec3() + Vec3::splat(0.5)
}

/// The mob of the id `id`, as `here` writes it.
fn mob_of<'a>(mobs: &'a HashMap<MobId, ServerMob>, id: &str) -> Result<&'a ServerMob, String> {
    id.parse::<MobId>()
        .ok()
        .and_then(|id| mobs.get(&id))
        .ok_or_else(|| format!("no mob {id} in the world: `here` lists those near the player"))
}

/// What an `act` did that its answer tells.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Done {
    pub ticket: u32,
    /// What the steps met on the way: the block a ray met before the one aimed at...
    pub notes: Vec<String>,
}

/// An `act` under way.
struct Job {
    ticket: u32,
    player: PlayerId,
    steps: VecDeque<Step>,
    running: Option<Running>,
    /// The number of the running step, from 1, for the notes.
    number: usize,
    notes: Vec<String>,
    /// The last time an input of the player took a part of it.
    moved: Instant,
}

/// The step an `act` is at.
struct Running {
    step: Step,
    /// Its inventory actions not given yet.
    actions: VecDeque<InventoryAction>,
    /// The inputs its hold still lasts.
    ticks: u32,
    /// Whether what its aim meets was noted.
    noted: bool,
}

/// What an input takes of a job.
enum Part {
    /// A part of a step, or nothing while the job is under way.
    Taken,
    /// The job ended before this input.
    Ended,
}

/// The `act`s of the agent, in their order.
#[derive(Default)]
pub struct Hands {
    jobs: VecDeque<Job>,
    finished: Vec<Done>,
}

impl Hands {
    /// Queues the steps of the `act` of `ticket`, for `player`.
    pub fn order(&mut self, ticket: u32, player: PlayerId, steps: Vec<Step>) {
        self.jobs.push_back(Job {
            ticket,
            player,
            steps: steps.into(),
            running: None,
            number: 0,
            notes: Vec::new(),
            moved: Instant::now(),
        });
    }

    /// Forgets every `act`, done or not: the tickets of those not answered.
    pub fn clear(&mut self) -> Vec<u32> {
        let finished = self.finished.drain(..).map(|done| done.ticket);
        let jobs = self.jobs.drain(..).map(|job| job.ticket);
        finished.chain(jobs).collect()
    }

    /// Forgets the `act`s of `tickets`, done or not.
    pub fn forget(&mut self, tickets: &[u32]) {
        self.finished.retain(|done| !tickets.contains(&done.ticket));
        self.jobs.retain(|job| !tickets.contains(&job.ticket));
    }

    /// The `act`s done since the last call, to answer.
    pub fn take_finished(&mut self) -> Vec<Done> {
        std::mem::take(&mut self.finished)
    }

    /// Gives up the `act`s whose player sent no input for `STALL`: their tickets.
    pub fn take_stalled(&mut self, now: Instant) -> Vec<u32> {
        let mut stalled = Vec::new();
        self.jobs.retain(|job| {
            let alive = now.saturating_duration_since(job.moved) < STALL;
            if !alive {
                stalled.push(job.ticket);
            }
            alive
        });
        stalled
    }

    /// Merges the steps of the `act`s into the inputs of the tick, in their order: each input of
    /// a player takes the next part of its first `act`. An input the server already simulated
    /// takes nothing.
    pub fn lend<'a>(
        &mut self,
        inputs: impl Iterator<Item = (PlayerId, &'a mut PlayerFrameInput)>,
        players: &HashMap<PlayerId, Player>,
        chunks: &ChunkMap,
        mobs: &HashMap<MobId, ServerMob>,
    ) {
        if self.jobs.is_empty() {
            return;
        }
        for (id, input) in inputs {
            let Some(player) = players.get(&id) else {
                continue;
            };
            if input.seq != 0 && input.seq <= player.last_input_seq {
                continue;
            }
            // a job that ended lets the next one take the same input
            while let Some(index) = self.jobs.iter().position(|job| job.player == id) {
                match self.jobs[index].take_part(input, player, chunks, mobs) {
                    Part::Taken => break,
                    Part::Ended => {
                        let job = self.jobs.remove(index).expect("found");
                        self.finished.push(Done {
                            ticket: job.ticket,
                            notes: job.notes,
                        });
                    }
                }
            }
        }
    }
}

impl Job {
    /// Gives `input` the next part of the job.
    fn take_part(
        &mut self,
        input: &mut PlayerFrameInput,
        player: &Player,
        chunks: &ChunkMap,
        mobs: &HashMap<MobId, ServerMob>,
    ) -> Part {
        self.moved = Instant::now();
        if self.running.is_none() {
            let Some(step) = self.steps.pop_front() else {
                return Part::Ended;
            };
            self.number += 1;
            self.running = Some(Running {
                actions: step.inventory.iter().copied().collect(),
                ticks: step.ticks(),
                noted: false,
                step,
            });
        }
        let running = self.running.as_mut().expect("set above");
        if !running.actions.is_empty() {
            let room =
                MAX_INVENTORY_ACTIONS_PER_INPUT.saturating_sub(input.inventory_actions.len());
            let given = room.min(running.actions.len());
            input
                .inventory_actions
                .extend(running.actions.drain(..given));
            // the buttons of the step, in the next input: after its inventory actions
            if running.actions.is_empty() && !running.step.holds() && running.step.hotbar.is_none()
            {
                self.running = None;
            }
            return Part::Taken;
        }
        let step = &running.step;
        if let Some(slot) = step.hotbar {
            input.hotbar_slot = slot;
        }
        for key in &step.keys {
            input.inputs.insert(key.action());
        }
        match step.click {
            Some(Click::Use) => {
                input.inputs.insert(NetworkAction::RightClick);
            }
            Some(Click::Hit) => {
                input.inputs.insert(NetworkAction::LeftClick);
            }
            None => {}
        }
        if let Some(camera) = aim(step, input, player, mobs) {
            input.camera = camera;
            if !running.noted {
                running.noted = true;
                if let Some(note) = met(step, input, player, chunks) {
                    self.notes.push(format!("step {}: {note}", self.number));
                }
            }
        }
        running.ticks -= 1;
        if running.ticks == 0 {
            self.running = None;
        }
        Part::Taken
    }
}

/// Where the ray of the player's aim starts with `input`: its eyes, or its centre in a view
/// from behind.
fn ray_origin(input: &PlayerFrameInput, player: &Player) -> Vec3 {
    match input.view_mode {
        ViewMode::FirstPerson => input.camera.translation,
        ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => player.position,
    }
}

/// The camera of `input` turned towards what `step` aims at, if it aims.
fn aim(
    step: &Step,
    input: &PlayerFrameInput,
    player: &Player,
    mobs: &HashMap<MobId, ServerMob>,
) -> Option<Transform> {
    let origin = ray_origin(input, player);
    let look = if let Some(cell) = step.block {
        let cell = IVec3::from_array(cell);
        // just inside the face, so that the ray meets it and not an edge
        let point = match step.face {
            Some(face) => centre(cell) + face.normal().as_vec3() * 0.45,
            None => centre(cell),
        };
        point - origin
    } else if let Some(id) = &step.mob {
        mob_of(mobs, id).ok()?.position - origin
    } else {
        Vec3::from_array(step.look?)
    };
    let ahead = input.camera.forward().as_vec3();
    Some(crate::bots::camera_at(
        input.camera.translation,
        look,
        ahead,
    ))
}

/// What the ray of a step aimed at a block meets instead of it, told.
fn met(
    step: &Step,
    input: &PlayerFrameInput,
    player: &Player,
    chunks: &ChunkMap,
) -> Option<String> {
    let cell = IVec3::from_array(step.block?);
    let hit = raycast(chunks, &input.camera, &player.position, input.view_mode);
    match hit {
        Some(hit) if hit.position == cell => None,
        Some(hit) => Some(format!(
            "the ray met {} at {:?} before {:?}",
            chunks.get_block(hit.position).map_or(
                "air".to_string(),
                shared::vehicles::blueprint::name_of_block
            ),
            hit.position.to_array(),
            cell.to_array()
        )),
        None => Some(format!("the ray met nothing at {:?}", cell.to_array())),
    }
}
