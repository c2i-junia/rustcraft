//! World edit (`shared::world::world_edit`): the orders of the operators that change a box of
//! the world at once, from the client's Architect mode (`EditOrder` in a feature message) or
//! from the chat (`/fill`, `/undo`, `/redo`).
//!
//! Each author's orders run in the order given. An order is checked when it starts (the author
//! is an operator, the box is within `MAX_EDIT_CELLS` and loaded, its blocks are fit) and then
//! applied chunk by chunk under a budget for the whole server per world tick
//! (`WORK_PER_TICK`), however large. What it changed is kept (`apply::ChunkRecord`) for
//! `/undo` and `/redo`, `HISTORY_STEPS` edits and `HISTORY_CELLS` cells per author at most.
//!
//! A chunk an edit changed in many cells is sent again whole to the clients that have it
//! (`forget_sent`), as a few kilobytes, rather than as thousands of block updates.

pub mod apply;

use std::collections::VecDeque;
use std::sync::Arc;

use bevy::math::IVec3;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::FeatureCodec;
use shared::messages::{FeatureMessage, FullChatMessage, PlayerId, ServerToClientMessage};
use shared::world::world_edit::{
    is_blueprint_name, is_filled, may_put, other_half, EditBox, EditKind, EditNews, EditOrder,
    EditRefusal, Fill, Mask, Material, Shape, MAX_BLUEPRINT_BYTES, MAX_EDIT_CELLS,
    MAX_MATERIAL_BLOCKS, MAX_STACK,
};
use shared::world::{global_block_to_chunk_pos, BlockData, ChunkMap};
use shared::{GameServerConfig, CHUNK_SIZE};

use self::apply::{apply_box, restore, ChunkRecord};
use crate::init::ServerLobby;
use crate::modules::ServerModule;
use crate::network::commands::SERVER_AUTHOR;
use crate::network::dispatcher::FeatureSet;
use crate::network::extensions::SendGameMessageExtension;
use crate::network::permissions::Permissions;
use crate::world::data::{SentChunks, ServerWorldMap};
use crate::world::saved_map::{Placement, SavedMap, MAP_CELLS};

// a blueprint, read as a saved map, is pasted as one edit
const _: () = assert!(MAP_CELLS <= MAX_EDIT_CELLS);

/// The work of the edits in a world tick, for all of them together: a cell gone through costs
/// 1, a cell changed `CHANGE_COST` more.
pub const WORK_PER_TICK: u64 = 1 << 18;
/// The time the edits may take of a world tick, whatever work is left: the machine and its load
/// decide how far they go (`bench_world_edit_the_largest_fill_and_its_undo`).
pub const TIME_PER_TICK: std::time::Duration = std::time::Duration::from_millis(8);
/// What a cell changed costs, on top of being gone through: its write and what it logs.
const CHANGE_COST: u64 = 8;
/// The cells an edit changes in a chunk from which the chunk is sent again whole rather than
/// cell by cell.
pub const RESEND_AT: usize = 64;
/// The most orders of an author that wait behind its edit under way.
const MOST_WAITING: usize = 8;
/// The most edits an author may undo.
pub const HISTORY_STEPS: usize = 32;
/// The most cells the edits an author may undo and redo hold, together.
pub const HISTORY_CELLS: usize = 1 << 22;
/// The longest a build that rises layer by layer takes from its first layer to its last, in
/// world ticks, whatever its height: past it, the layers come closer.
pub const RISE_TICKS: u32 = 3 * shared::TICKS_PER_SECOND as u32;
/// The most world ticks between two layers of a rising build: a low one takes less.
pub const LAYER_TICKS: u32 = shared::TICKS_PER_SECOND as u32 / 2;

/// The world ticks between two layers of a rising build of `layers` layers: at least one, so that
/// a very tall one rises a layer each tick.
pub fn layer_ticks(layers: usize) -> u32 {
    let gaps = layers.saturating_sub(1).max(1) as u32;
    (RISE_TICKS / gaps).clamp(1, LAYER_TICKS)
}

/// The world ticks between two news of an edit under way.
const PROGRESS_TICKS: u32 = 10;
/// The world ticks between two reminders of their access to the operators, should one have
/// been lost while their client was loading the world.
const ACCESS_REMINDER_TICKS: u32 = 200;

/// Where an order came from: its outcome is told in the chat to a command typed there, and to
/// the agent bridge for an agent's, by its ticket (`crate::agent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Tool,
    Chat,
    Agent(u32),
}

/// An order of the queue: one of an operator (`EditOrder`), or cells an agent puts.
enum Order {
    Edit(EditOrder),
    Cells(CellEdit),
}

/// Cells to put, each with its block or air, as one edit: an agent's build (`crate::agent`).
#[derive(Debug, Clone, Default)]
pub struct CellEdit {
    cells: HashMap<IVec3, Option<BlockData>>,
    /// Whether it is laid layer by layer, from the bottom up (`rising`) or from the top down
    /// (`sinking`).
    layers: Layers,
}

/// In which order the layers of y of a `CellEdit` are laid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Layers {
    /// All at once, as fast as the work of a tick allows.
    #[default]
    AtOnce,
    /// From the bottom up.
    Rising,
    /// From the top down: a dig reads best as it goes deeper.
    Sinking,
}

impl CellEdit {
    /// The same cells, laid layer by layer from the bottom up rather than at once: a layer of y
    /// each `layer_ticks` world ticks, over `RISE_TICKS` at most, still one step of the undo.
    pub fn rising(mut self) -> Self {
        self.layers = Layers::Rising;
        self
    }

    /// The same cells, laid layer by layer from the top down, as `rising` does from the bottom.
    pub fn sinking(mut self) -> Self {
        self.layers = Layers::Sinking;
        self
    }

    /// `rising`, or `sinking` when it clears more cells than it fills: a build goes up, a dig
    /// goes down.
    pub fn layered(self) -> Self {
        let cleared = self.cells.values().filter(|block| block.is_none()).count();
        match cleared * 2 > self.cells.len() {
            true => self.sinking(),
            false => self.rising(),
        }
    }

    /// Each cell it puts, with its block (none for air).
    pub fn cells(&self) -> impl Iterator<Item = (IVec3, Option<BlockData>)> + '_ {
        self.cells.iter().map(|(at, block)| (*at, *block))
    }

    /// Puts `block` at `at` (air for `None`), in place of what the edit put there before.
    pub fn put(&mut self, at: IVec3, block: Option<BlockData>) {
        self.cells.insert(at, block);
    }

    /// Puts the other half of each door, bed and wide canvas laid by its first half
    /// (`other_half`), as a hand lays them whole.
    pub fn complete(&mut self) {
        let halves: Vec<(IVec3, BlockData)> = self
            .cells
            .iter()
            .filter_map(|(at, block)| other_half(*at, block.as_ref()?))
            .collect();
        for (at, half) in halves {
            self.cells.insert(at, Some(half));
        }
    }

    /// What it puts at `at`, if it puts something there: none for air.
    pub fn at(&self, at: IVec3) -> Option<Option<BlockData>> {
        self.cells.get(&at).copied()
    }

    /// How many cells it puts.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The box of its cells, none when it has none.
    pub fn area(&self) -> Option<EditBox> {
        let mut cells = self.cells.keys();
        let first = *cells.next()?;
        let (min, max) = cells.fold((first, first), |(min, max), at| {
            (min.min(*at), max.max(*at))
        });
        Some(EditBox::new(min, max))
    }
}

/// What an edit puts in the cells it goes through.
enum Work {
    Fill {
        area: EditBox,
        shape: Shape,
        fill: Fill,
        material: Material,
        mask: Mask,
    },
    /// The map placed at each placement, the whole of each copy over what is there but its
    /// air when `skip_air`.
    Paste {
        map: Arc<SavedMap>,
        placements: Vec<Placement>,
        skip_air: bool,
    },
    /// What a record kept, put back.
    Restore,
    /// The cells of an agent's build.
    Cells(Arc<HashMap<IVec3, Option<BlockData>>>),
}

/// A part of an edit: the cells of a box within one chunk (of the `copy`-th placement of a
/// paste), or a record to put back.
enum Task {
    Cells {
        low: IVec3,
        high: IVec3,
        copy: usize,
    },
    Record(ChunkRecord),
}

impl Task {
    /// The cells it goes through.
    fn cells(&self) -> u64 {
        match self {
            Task::Cells { low, high, .. } => EditBox::new(*low, *high).volume(),
            Task::Record(record) => record.len() as u64,
        }
    }
}

/// An edit under way.
struct Job {
    author: PlayerId,
    origin: Origin,
    kind: EditKind,
    work: Work,
    tasks: VecDeque<Task>,
    total: u64,
    done: u64,
    changed: u64,
    /// What it changed, chunk by chunk, in order.
    record: Vec<ChunkRecord>,
    ticks: u32,
    /// The box it changes, for the log.
    area: Option<EditBox>,
    /// How it rises, for a build that rises layer by layer.
    rise: Option<Rise>,
}

/// How an edit rises (or sinks) layer by layer: its tasks come layer by layer from the bottom
/// (the top), each of one layer of y within a chunk.
struct Rise {
    /// The world ticks between two layers.
    layer_ticks: u32,
    /// The ticks it still waits before its next layer.
    wait: u32,
    /// The box of the cells of each layer, by its y.
    layers: HashMap<i32, EditBox>,
}

impl Job {
    fn new(
        author: PlayerId,
        origin: Origin,
        kind: EditKind,
        work: Work,
        tasks: VecDeque<Task>,
    ) -> Self {
        let total = tasks.iter().map(Task::cells).sum();
        Self {
            author,
            origin,
            kind,
            work,
            tasks,
            total,
            done: 0,
            changed: 0,
            record: Vec::new(),
            ticks: 0,
            area: None,
            rise: None,
        }
    }

    /// Whether it does a task this tick: not while it waits between two layers.
    fn is_ready(&self) -> bool {
        self.rise.as_ref().is_none_or(|rise| rise.wait == 0)
    }

    /// The layer of y of its next task, when it rises.
    fn next_layer(&self) -> Option<i32> {
        self.rise.as_ref()?;
        match self.tasks.front()? {
            Task::Cells { low, .. } => Some(low.y),
            Task::Record(_) => None,
        }
    }

    /// Does its next task: the work it took, and the chunk it changed in many cells, if so.
    fn step(&mut self, chunks: &mut ChunkMap) -> (u64, Option<IVec3>) {
        let Some(task) = self.tasks.pop_front() else {
            return (0, None);
        };
        let cells = task.cells();
        let record = match task {
            Task::Record(record) => restore(chunks, record),
            Task::Cells { low, high, copy } => match &self.work {
                Work::Fill {
                    area,
                    shape,
                    fill,
                    material,
                    mask,
                } => apply_box(chunks, low, high, |at, here| {
                    (is_filled(*shape, *fill, area, at) && mask.allows(here))
                        .then(|| material.at(at))
                }),
                Work::Paste {
                    map,
                    placements,
                    skip_air,
                } => {
                    let placement = placements[copy];
                    apply_box(chunks, low, high, |at, _| {
                        let block = map.cell(placement.to_local(at)?).map(|b| placement.turn(b));
                        (block.is_some() || !*skip_air).then_some(block)
                    })
                }
                Work::Restore => ChunkRecord::default(),
                Work::Cells(cells) => apply_box(chunks, low, high, |at, _| cells.get(&at).copied()),
            },
        };
        self.done += cells;
        let changed = record.len();
        self.changed += changed as u64;
        let resend = (changed >= RESEND_AT).then_some(record.chunk);
        if !record.is_empty() {
            self.record.push(record);
        }
        (cells + changed as u64 * CHANGE_COST, resend)
    }
}

/// What an author may undo and redo, the latest last.
#[derive(Default)]
struct History {
    undo: VecDeque<Vec<ChunkRecord>>,
    redo: Vec<Vec<ChunkRecord>>,
}

fn record_cells(record: &[ChunkRecord]) -> usize {
    record.iter().map(ChunkRecord::len).sum()
}

impl History {
    fn counts(&self) -> (u16, u16) {
        (self.undo.len() as u16, self.redo.len() as u16)
    }

    /// Keeps `record` to undo, forgetting the oldest edits beyond the limits.
    fn keep(&mut self, record: Vec<ChunkRecord>) {
        self.undo.push_back(record);
        let mut cells: usize = self
            .undo
            .iter()
            .chain(&self.redo)
            .map(|record| record_cells(record))
            .sum();
        while self.undo.len() > HISTORY_STEPS || (cells > HISTORY_CELLS && self.undo.len() > 1) {
            let Some(oldest) = self.undo.pop_front() else {
                break;
            };
            cells -= record_cells(&oldest);
        }
    }
}

/// The edits of the world: the orders received, those waiting, those under way, and what each
/// author may undo and paste.
#[derive(Default)]
pub struct WorldEdits {
    /// The orders received since the last tick, with their authors, in order.
    orders: Vec<(PlayerId, Order, Origin)>,
    waiting: HashMap<PlayerId, VecDeque<(Order, Origin)>>,
    jobs: VecDeque<Job>,
    histories: HashMap<PlayerId, History>,
    clipboards: HashMap<PlayerId, Arc<SavedMap>>,
    /// The blueprint each author is sending in parts, until its last part.
    uploads: HashMap<PlayerId, Upload>,
    /// What each player was last told of its access, and the ticks since.
    told: HashMap<PlayerId, (bool, u32)>,
    /// The outcomes of the agent's orders, by ticket, for the agent bridge to take
    /// (`crate::agent`): each order's last news, done or refused.
    pub agent_news: Vec<(u32, EditNews)>,
    /// The layers of the agent's rising builds laid, by ticket, for the agent bridge to take:
    /// the box of the layer and that of the whole build.
    pub agent_layers: Vec<(u32, EditBox, EditBox)>,
}

/// A blueprint coming in parts (`EditOrder::LoadBlueprint`): its name, the parts it comes in,
/// the next one expected, and the text of those received.
struct Upload {
    name: String,
    parts: u16,
    next: u16,
    text: String,
}

/// An edit done, for the log and the chat.
#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub author: PlayerId,
    pub origin: Origin,
    pub kind: EditKind,
    pub changed: u64,
    pub area: Option<EditBox>,
}

/// What a tick of the edits did.
#[derive(Debug, Default)]
pub struct TickOutcome {
    /// What to tell each author, in order.
    pub news: Vec<(PlayerId, EditNews, Origin)>,
    /// The chunks to send again whole to the clients that have them.
    pub resend: HashSet<IVec3>,
    pub finished: Vec<Finished>,
    /// The layers of the rising builds laid, in order: their origins, the boxes of the layers and
    /// of the whole builds.
    pub layers: Vec<(Origin, EditBox, EditBox)>,
}

/// The chunks the box meets, each with the part of the box within it.
fn chunk_parts(area: EditBox) -> impl Iterator<Item = (IVec3, IVec3)> {
    let low = global_block_to_chunk_pos(&area.min);
    let high = global_block_to_chunk_pos(&area.max);
    (low.x..=high.x).flat_map(move |x| {
        (low.y..=high.y).flat_map(move |y| {
            (low.z..=high.z).map(move |z| {
                let corner = IVec3::new(x, y, z) * CHUNK_SIZE;
                let part_low = area.min.max(corner);
                let part_high = area.max.min(corner + IVec3::splat(CHUNK_SIZE - 1));
                (part_low, part_high)
            })
        })
    })
}

/// Whether every chunk the box meets is loaded.
fn loaded(chunks: &ChunkMap, area: EditBox) -> bool {
    let low = global_block_to_chunk_pos(&area.min);
    let high = global_block_to_chunk_pos(&area.max);
    (low.x..=high.x).all(|x| {
        (low.y..=high.y)
            .all(|y| (low.z..=high.z).all(|z| chunks.is_chunk_loaded(IVec3::new(x, y, z))))
    })
}

fn cell_tasks(area: EditBox, copy: usize) -> impl Iterator<Item = Task> {
    chunk_parts(area).map(move |(low, high)| Task::Cells { low, high, copy })
}

/// The box `placement` fills.
fn placed_box(placement: &Placement) -> EditBox {
    let (min, max) = placement.bounds();
    EditBox::new(min, max)
}

impl WorldEdits {
    /// Takes an order of `author`, run on the next tick. A blueprint sent in parts is one order,
    /// taken with its last part.
    pub fn order(&mut self, author: PlayerId, order: EditOrder, origin: Origin) {
        let order = match order {
            EditOrder::LoadBlueprint {
                name,
                part,
                parts,
                text,
            } if parts > 1 => match self.join(author, name, part, parts, text) {
                Some(whole) => whole,
                None => return,
            },
            order => order,
        };
        self.orders.push((author, Order::Edit(order), origin));
    }

    /// Takes the cells `edit` of `author` as one order, run on the next tick: one step of its
    /// history, which its undo takes back whole.
    pub fn order_cells(&mut self, author: PlayerId, edit: CellEdit, origin: Origin) {
        self.orders.push((author, Order::Cells(edit), origin));
    }

    /// How many orders wait for the tick.
    pub fn waiting_orders(&self) -> usize {
        self.orders.len()
    }

    /// Hands the orders `author` gave by a command, past the `first` of the tick, to the agent
    /// bridge, by `ticket` (`Origin::Agent`): the bridge ran the command for its agent. Whether
    /// there was one.
    pub fn claim(&mut self, author: PlayerId, ticket: u32, first: usize) -> bool {
        let mut claimed = false;
        for (id, _, origin) in self.orders.iter_mut().skip(first) {
            if *id == author && *origin == Origin::Chat {
                *origin = Origin::Agent(ticket);
                claimed = true;
            }
        }
        claimed
    }

    /// Whether no order waits and no edit is under way.
    pub fn is_idle(&self) -> bool {
        self.orders.is_empty() && self.waiting.is_empty() && self.jobs.is_empty()
    }

    /// Adds a part of a blueprint to the author's: the whole blueprint as one order with its last
    /// part, or one that is refused should a part come out of turn or the whole be too large.
    fn join(
        &mut self,
        author: PlayerId,
        name: String,
        part: u16,
        parts: u16,
        text: String,
    ) -> Option<EditOrder> {
        if part == 0 {
            let upload = Upload {
                name: name.clone(),
                parts,
                next: 0,
                text: String::new(),
            };
            self.uploads.insert(author, upload);
        }
        let in_turn = self.uploads.get(&author).is_some_and(|upload| {
            upload.name == name
                && upload.parts == parts
                && upload.next == part
                && upload.text.len() + text.len() <= MAX_BLUEPRINT_BYTES
        });
        if !in_turn {
            self.uploads.remove(&author);
            // no part 0 of 0 is ever sent: refused as a bad blueprint
            return Some(EditOrder::LoadBlueprint {
                name,
                part: 0,
                parts: 0,
                text: String::new(),
            });
        }
        let upload = self.uploads.get_mut(&author)?;
        upload.text.push_str(&text);
        upload.next += 1;
        if upload.next < parts {
            return None;
        }
        let upload = self.uploads.remove(&author)?;
        Some(EditOrder::LoadBlueprint {
            name: upload.name,
            part: 0,
            parts: 1,
            text: upload.text,
        })
    }

    /// Forgets the orders, edits under way and clipboards of the players no longer here; their
    /// histories go with them.
    pub fn forget_gone(&mut self, here: impl Fn(PlayerId) -> bool) {
        self.waiting.retain(|id, _| here(*id));
        self.jobs.retain(|job| here(job.author));
        self.histories.retain(|id, _| here(*id));
        self.clipboards.retain(|id, _| here(*id));
        self.uploads.retain(|id, _| here(*id));
        self.told.retain(|id, _| here(*id));
    }

    /// The edits `author` may undo and redo.
    pub fn history_counts(&self, author: PlayerId) -> (u16, u16) {
        self.histories
            .get(&author)
            .map(History::counts)
            .unwrap_or_default()
    }

    /// Runs a world tick of the edits: starts the orders whose turn it is, then works the edits
    /// under way within `budget`. `may_edit` tells whether a player is an operator.
    pub fn tick(
        &mut self,
        chunks: &mut ChunkMap,
        may_edit: impl Fn(PlayerId) -> bool,
        budget: u64,
        out_of_time: impl Fn() -> bool,
    ) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        for (author, order, origin) in std::mem::take(&mut self.orders) {
            let waiting = self.waiting.entry(author).or_default();
            if waiting.len() >= MOST_WAITING {
                outcome
                    .news
                    .push((author, EditNews::Refused(EditRefusal::Busy), origin));
            } else {
                waiting.push_back((order, origin));
            }
        }
        let mut left = budget;
        // a task at least, so that an edit always goes on
        let mut stepped = false;
        let spent = |stepped: bool, left: u64| left == 0 || (stepped && out_of_time());
        loop {
            self.start_waiting(chunks, &may_edit, &mut outcome);
            if self.jobs.is_empty() || spent(stepped, left) {
                break;
            }
            // one task of each edit under way in turn, so that a large one does not hold the
            // others back
            let mut index = 0;
            let mut progressed = false;
            while index < self.jobs.len() && !spent(stepped, left) {
                let job = &mut self.jobs[index];
                if !job.is_ready() {
                    index += 1;
                    continue;
                }
                let layer = job.next_layer();
                let (work, resend) = job.step(chunks);
                stepped = true;
                progressed = true;
                left = left.saturating_sub(work.max(1));
                outcome.resend.extend(resend);
                // a layer laid whole: told, and the next one waits its turn
                let laid = layer.filter(|y| job.next_layer() != Some(*y));
                if let (Some(rise), Some(y)) = (job.rise.as_mut(), laid) {
                    rise.wait = rise.layer_ticks;
                    if let (Some(laid), Some(area)) = (rise.layers.get(&y), job.area) {
                        outcome.layers.push((job.origin, *laid, area));
                    }
                }
                if job.tasks.is_empty() {
                    let job = self.jobs.remove(index).expect("an edit at the index");
                    self.finish(job, &mut outcome);
                } else {
                    index += 1;
                }
            }
            // every edit left waits between two layers
            if !progressed {
                break;
            }
        }
        // the next tick starts with the next edit, should time run short before the others
        if self.jobs.len() > 1 {
            self.jobs.rotate_left(1);
        }
        for job in &mut self.jobs {
            job.ticks += 1;
            if let Some(rise) = job.rise.as_mut() {
                rise.wait = rise.wait.saturating_sub(1);
            }
            // at once, so that the author sees a long edit start, then now and then; a rising
            // build shows itself
            if job.ticks % PROGRESS_TICKS == 1 && job.rise.is_none() {
                let news = EditNews::Working {
                    done: job.done,
                    total: job.total,
                };
                outcome.news.push((job.author, news, job.origin));
            }
        }
        outcome
    }

    /// Starts the next order of each author with no edit under way, as long as they start no
    /// edit: a copy, a refusal.
    fn start_waiting(
        &mut self,
        chunks: &mut ChunkMap,
        may_edit: &impl Fn(PlayerId) -> bool,
        outcome: &mut TickOutcome,
    ) {
        let busy: HashSet<PlayerId> = self.jobs.iter().map(|job| job.author).collect();
        let mut authors: Vec<PlayerId> = self
            .waiting
            .iter()
            .filter(|(id, orders)| !busy.contains(*id) && !orders.is_empty())
            .map(|(id, _)| *id)
            .collect();
        authors.sort_unstable();
        for author in authors {
            while let Some((order, origin)) =
                self.waiting.get_mut(&author).and_then(VecDeque::pop_front)
            {
                let started = if may_edit(author) {
                    self.start(author, order, origin, chunks, outcome)
                } else {
                    Err(EditRefusal::NotOperator)
                };
                match started {
                    Ok(Some(job)) => {
                        self.jobs.push_back(job);
                        break;
                    }
                    Ok(None) => {}
                    Err(refusal) => {
                        outcome
                            .news
                            .push((author, EditNews::Refused(refusal), origin));
                    }
                }
            }
            if self.waiting.get(&author).is_some_and(VecDeque::is_empty) {
                self.waiting.remove(&author);
            }
        }
    }

    /// The edit `order` starts, or none for an order done at once.
    fn start(
        &mut self,
        author: PlayerId,
        order: Order,
        origin: Origin,
        chunks: &mut ChunkMap,
        outcome: &mut TickOutcome,
    ) -> Result<Option<Job>, EditRefusal> {
        let order = match order {
            Order::Edit(order) => order,
            Order::Cells(edit) => return start_cells(author, edit, origin, chunks).map(Some),
        };
        let fits = |area: &EditBox| {
            let cells = area.volume();
            match cells <= MAX_EDIT_CELLS {
                true => Ok(()),
                false => Err(EditRefusal::TooLarge { cells }),
            }
        };
        match order {
            EditOrder::Fill {
                area,
                shape,
                fill,
                material,
                mask,
            } => {
                fits(&area)?;
                if material.0.len() > MAX_MATERIAL_BLOCKS || !material.0.iter().all(may_put) {
                    return Err(EditRefusal::WrongBlock);
                }
                if !loaded(chunks, area) {
                    return Err(EditRefusal::NotLoaded);
                }
                let kind = match (&mask, material.is_air()) {
                    (_, true) => EditKind::Clear,
                    (Mask::Only(_), false) => EditKind::Replace,
                    _ => EditKind::Fill,
                };
                let work = Work::Fill {
                    area,
                    shape,
                    fill,
                    material,
                    mask,
                };
                let mut job = Job::new(author, origin, kind, work, cell_tasks(area, 0).collect());
                job.area = Some(area);
                Ok(Some(job))
            }
            EditOrder::Copy { area, cut } => {
                fits(&area)?;
                if !loaded(chunks, area) {
                    return Err(EditRefusal::NotLoaded);
                }
                let map = SavedMap::capture(chunks, area.min, area.max)
                    .map_err(|_| EditRefusal::NotLoaded)?;
                let size = map.size;
                let blocks = map.blocks() as u64;
                self.clipboards.insert(author, Arc::new(map));
                outcome
                    .news
                    .push((author, EditNews::Clipboard { size }, origin));
                if !cut {
                    let (undo, redo) = self.history_counts(author);
                    let done = EditNews::Done {
                        kind: EditKind::Copy,
                        changed: blocks,
                        undo,
                        redo,
                    };
                    outcome.news.push((author, done, origin));
                    return Ok(None);
                }
                let work = Work::Fill {
                    area,
                    shape: Shape::Cuboid,
                    fill: Fill::Solid,
                    material: Material::air(),
                    mask: Mask::All,
                };
                let mut job = Job::new(
                    author,
                    origin,
                    EditKind::Cut,
                    work,
                    cell_tasks(area, 0).collect(),
                );
                job.area = Some(area);
                Ok(Some(job))
            }
            EditOrder::Paste {
                at,
                turns,
                skip_air,
            } => {
                let map = self
                    .clipboards
                    .get(&author)
                    .cloned()
                    .ok_or(EditRefusal::EmptyClipboard)?;
                let placement = Placement::new(at, turns, map.size);
                let area = placed_box(&placement);
                if !loaded(chunks, area) {
                    return Err(EditRefusal::NotLoaded);
                }
                let work = Work::Paste {
                    map,
                    placements: vec![placement],
                    skip_air,
                };
                let mut job = Job::new(
                    author,
                    origin,
                    EditKind::Paste,
                    work,
                    cell_tasks(area, 0).collect(),
                );
                job.area = Some(area);
                Ok(Some(job))
            }
            EditOrder::Stack { area, step, count } => {
                let unit = step.abs().max_element() == 1 && step.abs().element_sum() == 1;
                if !unit || count == 0 || count > MAX_STACK {
                    return Err(EditRefusal::WrongStack);
                }
                let cells = area.volume() * u64::from(count);
                if cells > MAX_EDIT_CELLS {
                    return Err(EditRefusal::TooLarge { cells });
                }
                let size = area.size();
                let copies: Vec<EditBox> = (1..=i32::from(count))
                    .map(|k| area.moved(step * size * k))
                    .collect();
                if !loaded(chunks, area) || !copies.iter().all(|copy| loaded(chunks, *copy)) {
                    return Err(EditRefusal::NotLoaded);
                }
                let map = SavedMap::capture(chunks, area.min, area.max)
                    .map_err(|_| EditRefusal::NotLoaded)?;
                let placements: Vec<Placement> = copies
                    .iter()
                    .map(|copy| Placement::new(copy.min, 0, size))
                    .collect();
                let tasks = copies
                    .iter()
                    .enumerate()
                    .flat_map(|(index, copy)| cell_tasks(*copy, index))
                    .collect();
                let work = Work::Paste {
                    map: Arc::new(map),
                    placements,
                    skip_air: false,
                };
                let mut job = Job::new(author, origin, EditKind::Stack, work, tasks);
                job.area = Some(EditBox::new(
                    area.min
                        .min(copies.last().map_or(area.min, |copy| copy.min)),
                    area.max
                        .max(copies.last().map_or(area.max, |copy| copy.max)),
                ));
                Ok(Some(job))
            }
            EditOrder::SaveBlueprint { name, area } => {
                fits(&area)?;
                if !is_blueprint_name(&name) {
                    return Err(EditRefusal::BadBlueprint);
                }
                if !loaded(chunks, area) {
                    return Err(EditRefusal::NotLoaded);
                }
                let map = SavedMap::capture(chunks, area.min, area.max)
                    .map_err(|_| EditRefusal::NotLoaded)?;
                let text = map.to_ron();
                outcome
                    .news
                    .push((author, EditNews::Blueprint { name, text }, origin));
                Ok(None)
            }
            EditOrder::LoadBlueprint {
                name,
                part,
                parts,
                text,
            } => {
                // whole, as `order` joins the parts
                let whole = (part, parts) == (0, 1);
                if !whole || text.len() > MAX_BLUEPRINT_BYTES || !is_blueprint_name(&name) {
                    return Err(EditRefusal::BadBlueprint);
                }
                let (map, missing) = SavedMap::parse_lenient(&text).map_err(|err| {
                    debug!("Blueprint {name} of {author}: {err}");
                    EditRefusal::BadBlueprint
                })?;
                let size = map.size;
                self.clipboards.insert(author, Arc::new(map));
                let news = EditNews::BlueprintLoaded {
                    name,
                    size,
                    missing,
                };
                outcome.news.push((author, news, origin));
                Ok(None)
            }
            EditOrder::Undo => {
                let record = self
                    .histories
                    .get_mut(&author)
                    .and_then(|history| history.undo.pop_back())
                    .ok_or(EditRefusal::NothingToUndo)?;
                let tasks = record.into_iter().rev().map(Task::Record).collect();
                Ok(Some(Job::new(
                    author,
                    origin,
                    EditKind::Undo,
                    Work::Restore,
                    tasks,
                )))
            }
            EditOrder::Redo => {
                let record = self
                    .histories
                    .get_mut(&author)
                    .and_then(|history| history.redo.pop())
                    .ok_or(EditRefusal::NothingToRedo)?;
                let tasks = record.into_iter().rev().map(Task::Record).collect();
                Ok(Some(Job::new(
                    author,
                    origin,
                    EditKind::Redo,
                    Work::Restore,
                    tasks,
                )))
            }
        }
    }

    /// Keeps what `job` changed in its author's history, and tells it.
    fn finish(&mut self, job: Job, outcome: &mut TickOutcome) {
        let history = self.histories.entry(job.author).or_default();
        match job.kind {
            EditKind::Undo => history.redo.push(job.record),
            EditKind::Redo => history.keep(job.record),
            _ if job.record.is_empty() => {}
            _ => {
                history.redo.clear();
                history.keep(job.record);
            }
        }
        let (undo, redo) = history.counts();
        let news = EditNews::Done {
            kind: job.kind,
            changed: job.changed,
            undo,
            redo,
        };
        outcome.news.push((job.author, news, job.origin));
        outcome.finished.push(Finished {
            author: job.author,
            origin: job.origin,
            kind: job.kind,
            changed: job.changed,
            area: job.area,
        });
    }
}

/// The edit that puts the cells of `edit`: refused when it holds too many, a block an edit may
/// not lay, or a cell of a chunk not loaded.
fn start_cells(
    author: PlayerId,
    edit: CellEdit,
    origin: Origin,
    chunks: &ChunkMap,
) -> Result<Job, EditRefusal> {
    let cells = edit.len() as u64;
    if cells > MAX_EDIT_CELLS {
        return Err(EditRefusal::TooLarge { cells });
    }
    if !edit.cells.values().flatten().all(may_put) {
        return Err(EditRefusal::WrongBlock);
    }
    // each chunk met, with the box of its cells; and each layer of each chunk when it rises
    let rises = edit.layers != Layers::AtOnce;
    let mut parts: HashMap<(IVec3, i32), (IVec3, IVec3)> = HashMap::default();
    for at in edit.cells.keys() {
        let layer = if rises { at.y } else { 0 };
        let part = parts
            .entry((global_block_to_chunk_pos(at), layer))
            .or_insert((*at, *at));
        *part = (part.0.min(*at), part.1.max(*at));
    }
    if !parts
        .keys()
        .all(|(chunk, _)| chunks.is_chunk_loaded(*chunk))
    {
        return Err(EditRefusal::NotLoaded);
    }
    let mut parts: Vec<((IVec3, i32), (IVec3, IVec3))> = parts.into_iter().collect();
    // layer by layer from the bottom (the top when it sinks), in the order of the chunks, so that
    // an edit runs the same each time
    let down = edit.layers == Layers::Sinking;
    parts.sort_unstable_by_key(|((chunk, layer), _)| {
        (if down { -*layer } else { *layer }, chunk.to_array())
    });
    let mut layers: HashMap<i32, EditBox> = HashMap::default();
    for (_, (low, high)) in parts.iter().filter(|_| rises) {
        let layer = layers.entry(low.y).or_insert(EditBox::new(*low, *high));
        *layer = EditBox::new(layer.min.min(*low), layer.max.max(*high));
    }
    let tasks = parts
        .into_iter()
        .map(|(_, (low, high))| Task::Cells { low, high, copy: 0 })
        .collect();
    let area = edit.area();
    let mut job = Job::new(
        author,
        origin,
        EditKind::Paste,
        Work::Cells(Arc::new(edit.cells)),
        tasks,
    );
    job.area = area;
    if rises {
        job.rise = Some(Rise {
            layer_ticks: layer_ticks(layers.len()),
            wait: 0,
            layers,
        });
    }
    Ok(job)
}

/// Has every client that holds one of `chunks` sent it again whole, with the next chunks it is
/// sent: its block updates of the tick are dropped (`broadcast_block_changes_system` sends
/// those of the chunks it holds only).
pub fn forget_sent(sent: &mut HashMap<PlayerId, SentChunks>, chunks: &HashSet<IVec3>) {
    if chunks.is_empty() {
        return;
    }
    for sent in sent.values_mut() {
        let mut forgot = false;
        for chunk in chunks {
            if sent.chunks.remove(chunk) {
                sent.kept.held.remove(chunk);
                forgot = true;
            }
        }
        if forgot {
            // looked at again from the nearest
            sent.progress = None;
            sent.portal_progress = None;
        }
    }
}

/// Whether the player `id` may edit the world: an operator, or the player of a solo world.
pub fn may_edit(
    id: PlayerId,
    lobby: &ServerLobby,
    permissions: &Permissions,
    config: &GameServerConfig,
) -> bool {
    lobby.players.get(&id).is_some_and(|player| {
        permissions.may_run(&player.name, player.account, config.is_owner(id))
    })
}

/// `may_edit`, from the resources of `world`.
fn may_edit_in(world: &World, id: PlayerId) -> bool {
    match (
        world.get_resource::<ServerLobby>(),
        world.get_resource::<Permissions>(),
        world.get_resource::<GameServerConfig>(),
    ) {
        (Some(lobby), Some(permissions), Some(config)) => may_edit(id, lobby, permissions, config),
        _ => false,
    }
}

fn send(server: &mut RenetServer, id: PlayerId, news: &EditNews) {
    match news.encode() {
        Ok(msg) => server.send_game_message(id, ServerToClientMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

/// The answer in the chat to a command whose edit ended so.
pub fn chat_answer(news: &EditNews) -> Option<String> {
    let answer = match news {
        EditNews::Done {
            kind,
            changed,
            undo,
            ..
        } => match kind {
            EditKind::Undo => {
                format!("Undid an edit: {changed} blocks put back ({undo} left to undo)")
            }
            EditKind::Redo => format!("Redid an edit: {changed} blocks changed"),
            EditKind::Copy => format!("Copied {changed} blocks"),
            _ => format!("Changed {changed} blocks (/undo takes them back)"),
        },
        EditNews::Refused(refusal) => match refusal {
            EditRefusal::NotOperator => "World edit is for operators".to_string(),
            EditRefusal::TooLarge { cells } => {
                format!("Too large: {cells} cells, {MAX_EDIT_CELLS} at most")
            }
            EditRefusal::NotLoaded => "Part of the box is not loaded".to_string(),
            EditRefusal::WrongBlock => "That block cannot be laid by an edit".to_string(),
            EditRefusal::NothingToUndo => "Nothing to undo".to_string(),
            EditRefusal::NothingToRedo => "Nothing to redo".to_string(),
            EditRefusal::EmptyClipboard => "The clipboard is empty".to_string(),
            EditRefusal::Busy => "Too many edits are waiting".to_string(),
            EditRefusal::WrongStack => "A stack takes 1 to 64 copies along an axis".to_string(),
            EditRefusal::BadBlueprint => "That blueprint cannot be read".to_string(),
        },
        EditNews::BlueprintLoaded {
            name,
            size,
            missing,
        } => {
            let mut answer = format!(
                "{name} is copied, {} by {} by {}: /paste lays it",
                size.x, size.y, size.z
            );
            if !missing.is_empty() {
                answer.push_str(&format!(" (blocks not here: {})", missing.join(", ")));
            }
            answer
        }
        EditNews::Access(_)
        | EditNews::Working { .. }
        | EditNews::Clipboard { .. }
        | EditNews::Blueprint { .. } => {
            return None;
        }
    };
    Some(answer)
}

/// Runs the edits of the world tick, tells their authors how they went and has the chunks they
/// changed much sent again.
pub fn world_edit_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (permissions, config): (Res<Permissions>, Res<GameServerConfig>),
) {
    let world_map = world_map.as_mut();
    let edits = &mut world_map.world_edit;
    edits.forget_gone(|id| world_map.players.contains_key(&id));
    if edits.orders.is_empty() && edits.jobs.is_empty() {
        return;
    }
    shared::perf_scope!("server.world_edit");
    let started = std::time::Instant::now();
    let outcome = edits.tick(
        &mut world_map.chunks,
        |id| may_edit(id, &lobby, &permissions, &config),
        WORK_PER_TICK,
        || started.elapsed() > TIME_PER_TICK,
    );
    for (id, news, origin) in &outcome.news {
        send(&mut server, *id, news);
        if let Origin::Agent(ticket) = origin {
            if matches!(
                news,
                EditNews::Done { .. } | EditNews::BlueprintLoaded { .. } | EditNews::Refused(_)
            ) {
                edits.agent_news.push((*ticket, news.clone()));
            }
        }
        if *origin == Origin::Chat {
            if let Some(content) = chat_answer(news) {
                let line = FullChatMessage {
                    author: SERVER_AUTHOR.to_string(),
                    content,
                    timestamp: shared::utils::unix_time_ms(),
                };
                server.send_game_message(*id, ServerToClientMessage::ChatMessage(line));
            }
        }
    }
    for (origin, layer, area) in &outcome.layers {
        if let Origin::Agent(ticket) = origin {
            edits.agent_layers.push((*ticket, *layer, *area));
        }
    }
    for done in &outcome.finished {
        let name = lobby
            .players
            .get(&done.author)
            .map_or("?", |player| player.name.as_str());
        match done.area {
            Some(area) => info!(
                "World edit by {name}: {:?} of {} to {}, {} blocks changed",
                done.kind, area.min, area.max, done.changed
            ),
            None => info!(
                "World edit by {name}: {:?}, {} blocks changed",
                done.kind, done.changed
            ),
        }
    }
    forget_sent(&mut world_map.sent_chunks, &outcome.resend);
}

/// Tells each player whether it may edit the world when it joins and when that changes, and
/// reminds the operators of it now and then.
pub fn world_edit_access_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (permissions, config): (Res<Permissions>, Res<GameServerConfig>),
) {
    let told = &mut world_map.world_edit.told;
    told.retain(|id, _| lobby.players.contains_key(id));
    for &id in lobby.players.keys() {
        let allowed = may_edit(id, &lobby, &permissions, &config);
        let entry = told.entry(id).or_insert((!allowed, 0));
        entry.1 += 1;
        let remind = allowed && entry.1 >= ACCESS_REMINDER_TICKS;
        if entry.0 != allowed || remind {
            *entry = (allowed, 0);
            send(&mut server, id, &EditNews::Access(allowed));
        }
    }
}

/// The world edit: its orders, and its systems' set, always on: only the operators edit.
pub struct WorldEditModule;

impl ServerModule for WorldEditModule {
    fn id(&self) -> &'static str {
        "world_edit"
    }

    fn sets(&self) -> &'static [FeatureSet] {
        &[FeatureSet::WorldEdit]
    }

    fn build(&self, app: &mut App) {
        crate::modules::gate_sets(app, self.sets(), self.feature());
    }

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != EditOrder::FEATURE {
            return false;
        }
        match EditOrder::decode(msg) {
            Ok(mut order) => {
                // the parts of a blueprint are kept until the last one for operators only
                if let EditOrder::LoadBlueprint { parts, text, .. } = &mut order {
                    if !may_edit_in(world, client_id) {
                        *parts = 0;
                        *text = String::new();
                    }
                }
                if let Some(mut world_map) = world.get_resource_mut::<ServerWorldMap>() {
                    world_map.world_edit.order(client_id, order, Origin::Tool);
                }
            }
            Err(err) => debug!("Client {client_id}: {err}"),
        }
        true
    }
}

/// Orders for `author` the fill of `/fill`: the box between `corners`, relative to its feet
/// where they say `~`.
pub fn fill_command(
    world_map: &mut ServerWorldMap,
    author: PlayerId,
    corners: [[shared::commands::Coordinate; 3]; 2],
    material: Material,
    (fill, shape, mask): (Fill, Shape, Mask),
) {
    let Some(player) = world_map.players.get(&author) else {
        return;
    };
    let feet = player.position - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    let [a, b] = corners.map(|[x, y, z]| {
        Vec3::new(
            x.from(feet.x, false),
            y.from(feet.y, false),
            z.from(feet.z, false),
        )
        .floor()
        .as_ivec3()
    });
    let order = EditOrder::Fill {
        area: EditBox::new(a, b),
        shape,
        fill,
        material,
        mask,
    };
    world_map.world_edit.order(author, order, Origin::Chat);
}

#[cfg(test)]
mod tests;
