//! The replays of the rounds of the mini-games (`ServerToClientMessage::Replay`): the client plays
//! again, in its own world, what it received over the window the server names, as it received it.
//!
//! The client keeps what it applied of the world (`tape`), then, for a replay, takes the
//! world back to the start of the window and applies the frames of the window again, at the
//! replay's speed, through the code that applied them in the game
//! (`network::world::update_world_from_network`, `Replays::feed`): the same players, mobs,
//! projectiles, items, effects and blocks, in the same order. Each pass starts from the scene as
//! it was at the start of the window: the players, mobs and items drawn are taken away
//! (`reset_the_scene`), the blocks changed since are set back (`Playing::rewind`), and the scene
//! is told again from the tape (`Replica::opening`). While it plays, the messages of the world the
//! server sends wait (`Replays::held`), and are applied once it ends, after the world is given
//! back as the tape left it.
//!
//! The player of this client plays as another player, its double (`tape::DOUBLE`), and its own
//! body is hidden. The camera follows a player of the replay, behind it or through its eyes
//! (`view`).

pub mod file;
pub mod hud;
pub mod offline;
pub mod tape;
pub mod view;

use bevy::prelude::*;
use shared::messages::{
    DroppedItemsUpdate, ItemRemoval, PlayerId, PlayerMotion, ReplayView, ServerToClientMessage,
};
use shared::players::Player;

use crate::mob::{ClientMobs, MobEntities};
use crate::player::interpolation::RemoteClock;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::world::{BlockChanged, ClientWorldMap};

use tape::{BlockChange, Reel, Tape, DOUBLE};

/// How long the end of the window holds before the next pass, in seconds.
const HOLD_SECONDS: f32 = 0.6;

/// The replay the server asked for last, none once it ended it.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ReplaySent(pub Option<ReplayView>);

/// The tape, and the replay that plays.
#[derive(Resource, Default)]
pub struct Replays {
    pub tape: Tape,
    pub playing: Option<Playing>,
    /// The messages of the world that came while a replay played, in order: applied once it
    /// ended.
    pub held: Vec<ServerToClientMessage>,
    /// What the network applies next, before what came: the frames of the replay due, or the
    /// world given back and what waited meanwhile. Whether each is kept on the tape.
    pub feed: Vec<(ServerToClientMessage, bool)>,
}

impl Replays {
    /// How fast the picture goes: the replay's speed while one plays, so that what lasts a time
    /// (a flash of a hurt) lasts as long in the replay's clock as it did in the game's.
    pub fn pace(replays: Option<&Self>) -> f32 {
        replays
            .and_then(|replays| replays.playing.as_ref())
            .map_or(1.0, |playing| playing.view.speed.max(0.05))
    }

    /// Whether a replay plays: the messages of the world wait meanwhile.
    pub fn plays(&self) -> bool {
        self.playing.is_some()
    }

    /// The messages to apply before those that came, and whether each is kept on the tape.
    pub fn take_feed(&mut self) -> Vec<(ServerToClientMessage, bool)> {
        std::mem::take(&mut self.feed)
    }
}

/// What the camera shows of a replay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eyes {
    /// Behind the player followed, a little above it.
    #[default]
    Behind,
    /// Through the eyes of the player followed, what it holds in its hand.
    Own,
}

/// Where a replay is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// The scene is taken back to the start of the window, then told again.
    Rewind,
    /// The frames play: the pass began at this time of the game, in seconds.
    Playing { since: f64 },
    /// The world goes back to the end of the tape, then the replay is over.
    Closing,
}

/// A replay that plays: its reel, the view the server sent, where it is, the frames applied
/// (`next`), the frames whose blocks the map holds (`blocks`), its passes, the player the camera
/// follows and how.
pub struct Playing {
    pub reel: Reel,
    pub view: ReplayView,
    pub stage: Stage,
    pub next: usize,
    pub blocks: usize,
    /// Whether the map holds the blocks changed after the window.
    pub after: bool,
    pub pass: u32,
    pub follow: usize,
    pub eyes: Eyes,
    /// The file the replay was saved to.
    pub saved: Option<std::path::PathBuf>,
}

impl Playing {
    fn new(reel: Reel, view: ReplayView) -> Self {
        // the map holds every frame of the window, and what came after it
        let blocks = reel.frames.len();
        Self {
            reel,
            view,
            stage: Stage::Rewind,
            next: 0,
            blocks,
            after: true,
            pass: 0,
            follow: 0,
            eyes: Eyes::default(),
            saved: None,
        }
    }

    /// The tick of the server a tick of the window is drawn at: the window at the replay's
    /// speed, from its start. A replay slowed down is drawn as slowly by the clocks of the
    /// others, which take the ticks that come.
    pub fn tick(&self, tick: u64) -> u64 {
        let from = self.reel.from as f64;
        let at = from + (tick as f64 - from) / f64::from(self.view.speed.max(0.05));
        at.max(0.0).round() as u64
    }

    /// The tick of the window the replay is at, `seconds` into the pass.
    fn clock(&self, seconds: f64) -> f64 {
        let ticks = seconds * shared::REALTIME_TICKS_PER_SECOND as f64;
        self.reel.from as f64 + ticks * f64::from(self.view.speed)
    }

    /// The players the camera may follow, those the server named first: this client's own as
    /// its double.
    pub fn followed(&self, shown: &[PlayerId]) -> Vec<PlayerId> {
        let own = self.reel.own;
        let id = |player: PlayerId| if player == own { DOUBLE } else { player };
        let mut players: Vec<PlayerId> = self.view.focus.iter().map(|&p| id(p)).collect();
        for &player in shown {
            if !players.contains(&player) {
                players.push(player);
            }
        }
        players.retain(|player| shown.contains(player));
        players
    }
}

pub fn replay_plugin(app: &mut App) {
    app.init_resource::<Replays>()
        .init_resource::<ReplaySent>()
        .add_systems(OnEnter(GameState::PreGameLoading), forget_the_replays)
        .add_systems(OnEnter(GameState::Menu), offline::stop_watching)
        .add_systems(
            PreUpdate,
            run_the_replay
                .before(crate::network::setup::poll_network_messages)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(Last, keep_the_frame.run_if(in_state(GameState::Game)))
        .add_message::<hud::ReplayAsk>()
        .add_systems(
            Update,
            (
                offline::start_watching,
                hud::replay_keys,
                hud::answer_the_asks,
                hud::draw_the_panel,
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_plugins(view::view_plugin);
}

/// Forgets the tape and the replay of a session that ended.
fn forget_the_replays(mut replays: ResMut<Replays>, mut sent: ResMut<ReplaySent>) {
    *replays = Replays::default();
    sent.0 = None;
}

/// Ends the frame of the tape: the blocks the map changed in it, and the player of this client
/// as the others see it. While a replay plays, nothing is kept: what changes is the replay's.
fn keep_the_frame(
    mut replays: ResMut<Replays>,
    mut world: ResMut<ClientWorldMap>,
    target: Res<crate::network::TargetServer>,
    own: Query<&Player, With<CurrentPlayerMarker>>,
) {
    world.blocks.keep_journal(true);
    let journal = world.blocks.take_journal();
    if replays.plays() {
        return;
    }
    let replays = replays.as_mut();
    replays.tape.own = target.session_token;
    if let Ok(player) = own.single() {
        replays.tape.record_own(PlayerMotion::of(player));
    }
    let blocks = &world.blocks;
    replays
        .tape
        .end_frame(journal, |at| blocks.get_block(at).copied());
}

/// Starts the replay the server asked for, plays its frames as they come due, and gives the
/// world back once it ended.
fn run_the_replay(world: &mut World) {
    let sent = world.resource::<ReplaySent>().0.clone();
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    world.resource_scope(|world, mut replays: Mut<Replays>| {
        let replays = replays.as_mut();
        match (&sent, &mut replays.playing) {
            (Some(view), None) => {
                // a window the tape does not hold is not played
                let Some(reel) = replays.tape.reel(view.from, view.to) else {
                    warn!(
                        "The replay of the ticks {} to {} is no longer on the tape",
                        view.from, view.to
                    );
                    world.resource_mut::<ReplaySent>().0 = None;
                    return;
                };
                replays.playing = Some(Playing::new(reel, view.clone()));
            }
            (Some(view), Some(playing)) => {
                if (view.from, view.to) == (playing.reel.from, playing.reel.to) {
                    playing.view = view.clone();
                } else {
                    // another window: the world goes back first
                    playing.stage = Stage::Closing;
                }
            }
            (None, Some(playing)) => playing.stage = Stage::Closing,
            (None, None) => return,
        }
        let Some(playing) = replays.playing.as_mut() else {
            return;
        };
        match playing.stage {
            Stage::Rewind => {
                replays.feed.extend(reset_the_scene(world));
                playing.rewind(world);
                let own = playing.reel.own;
                let opening = playing.reel.opening.opening();
                for message in &opening {
                    if let Some(message) = tape::retarget(message, own, |t| playing.tick(t)) {
                        replays.feed.push((message, false));
                    }
                }
                playing.next = 0;
                playing.stage = Stage::Playing { since: now };
            }
            Stage::Playing { since } => {
                let clock = playing.clock(now - since);
                let own = playing.reel.own;
                while let Some(frame) = playing.reel.frames.get(playing.next) {
                    if frame.tick as f64 > clock {
                        break;
                    }
                    for message in &frame.messages {
                        if let Some(message) = tape::retarget(message, own, |t| playing.tick(t)) {
                            replays.feed.push((message, false));
                        }
                    }
                    playing.next += 1;
                    if playing.next > playing.blocks {
                        let changes = frame.blocks.clone();
                        set_blocks(world, changes.iter().map(|c| (c.at, c.before, c.after)));
                        playing.blocks = playing.next;
                    }
                }
                let end = playing.reel.to as f64 + f64::from(HOLD_SECONDS) * 60.0;
                if playing.next >= playing.reel.frames.len() && clock > end {
                    playing.pass += 1;
                    playing.stage = Stage::Rewind;
                }
            }
            Stage::Closing => {
                replays.feed.extend(reset_the_scene(world));
                playing.give_back(world);
                for message in playing.reel.closing.opening() {
                    replays.feed.push((message, false));
                }
                let held = std::mem::take(&mut replays.held);
                replays
                    .feed
                    .extend(held.into_iter().map(|message| (message, true)));
                replays.playing = None;
                if world.resource::<ReplaySent>().0.is_none() {
                    return;
                }
                // another window: it starts at the next frame
            }
        }
        // what the replay did to the map is not kept on the tape
        world.resource_mut::<ClientWorldMap>().blocks.take_journal();
    });
}

impl Playing {
    /// Takes the blocks of the map back to the start of the window: those of the frames
    /// applied, and of what came after the window while the map holds them, undone from the last.
    fn rewind(&mut self, world: &mut World) {
        let applied = self.blocks.min(self.reel.frames.len());
        let mut done: Vec<BlockChange> = self.reel.frames[..applied]
            .iter()
            .flat_map(|frame| frame.blocks.iter().copied())
            .collect();
        if self.after {
            done.extend(self.reel.after.iter().copied());
        }
        set_blocks(world, done.iter().rev().map(|c| (c.at, c.after, c.before)));
        self.blocks = 0;
        self.after = false;
    }

    /// Gives the world back as the tape left it: the blocks of the rest of the window and of
    /// what came after.
    fn give_back(&mut self, world: &mut World) {
        let applied = self.blocks.min(self.reel.frames.len());
        let mut rest: Vec<BlockChange> = self.reel.frames[applied..]
            .iter()
            .flat_map(|frame| frame.blocks.iter().copied())
            .collect();
        if !self.after {
            rest.extend(self.reel.after.iter().copied());
        }
        set_blocks(world, rest.iter().map(|c| (c.at, c.before, c.after)));
        self.blocks = self.reel.frames.len();
        self.after = true;
    }
}

/// Sets each block of `changes` from what it was to what it becomes, as an update of the server
/// would (`apply_block_update`): its chunk meshed again, its sounds and its dust.
fn set_blocks(
    world: &mut World,
    changes: impl Iterator<
        Item = (
            IVec3,
            Option<shared::world::BlockData>,
            Option<shared::world::BlockData>,
        ),
    >,
) {
    let mut changed = Vec::new();
    {
        let mut map = world.resource_mut::<ClientWorldMap>();
        for (at, _, to) in changes {
            let before = map.blocks.get_block(at).copied();
            match to {
                Some(block) => map.blocks.set_block(at, block),
                None => {
                    map.blocks.remove_block(at);
                }
            }
            let after = map.blocks.get_block(at).copied();
            if after != before {
                changed.push(BlockChanged {
                    position: at,
                    before,
                    after,
                    by_local_player: false,
                });
            }
        }
    }
    world.write_message_batch(changed);
}

/// Takes away what the replay draws of the world but its blocks: the other players, the
/// mobs, the dropped items, the primed TNT and the open chests; the clock of the others starts
/// anew. The local player stays. Gives what the network applies first for that.
fn reset_the_scene(world: &mut World) -> [(ServerToClientMessage, bool); 2] {
    let players: Vec<PlayerId> = {
        let mut query = world.query_filtered::<&Player, Without<CurrentPlayerMarker>>();
        query.iter(world).map(|player| player.id).collect()
    };
    for id in players {
        crate::player::remove_player(world, id);
    }
    let mobs = world.resource_mut::<MobEntities>().take_all();
    for entity in mobs {
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    world.resource_mut::<ClientMobs>().clear();
    let items = world
        .resource::<crate::dropped_items::DroppedItemEntities>()
        .ids();
    if !items.is_empty() {
        world.write_message(DroppedItemsUpdate {
            tick: 0,
            upserts: Vec::new(),
            removals: items
                .into_iter()
                .map(|id| (id, ItemRemoval::Gone))
                .collect(),
        });
    }
    *world.resource_mut::<RemoteClock>() = RemoteClock::default();
    world
        .resource_mut::<crate::player::PlayerNews>()
        .snapshots
        .clear();
    [
        (ServerToClientMessage::PrimedTnts(Vec::new()), false),
        (ServerToClientMessage::ChestLids(Vec::new()), false),
    ]
}
