use bevy::prelude::*;
use bevy_platform::collections::HashSet;
use serde::{Deserialize, Serialize};

use super::mob::PackedRotation;
use super::PlayerId;
use crate::gravity::Gravity;
use crate::players::accessories::WornPassives;
use crate::players::armour::WornArmour;
use crate::players::effects::StatusEffects;
use crate::players::experience::Experience;
use crate::players::fencing::Fencing;
use crate::players::game_mode::{DeathCause, GameMode};
use crate::players::hands::HandUses;
use crate::players::movement::Footwork;
use crate::players::riding::Riding;
use crate::players::sitting::Seat;
use crate::players::skin::PlayerSkin;
use crate::players::sleeping::Rest;
use crate::players::{
    inventory::InventoryAction, Held, Inventory, MovementState, Player, ViewMode,
};
use crate::world::{CombatStyle, Container, Furnace};

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Eq, Hash)]
pub enum NetworkAction {
    MoveForward,
    MoveRight,
    MoveBackward,
    MoveLeft,
    JumpOrFlyUp,
    SneakOrFlyDown,
    ToggleFlyMode,
    LeftClick,
    RightClick,
    /// Sent while the player sprints. It starts a sprint while moving forward, which the
    /// simulation keeps as long as the player moves forward and does not sneak.
    Sprint,
    /// Sent while a UI is open: a bow being drawn is let down without shooting.
    LowerBow,
    /// Sent in the input where the jump key goes down: in the air, it opens the elytra worn
    /// (`movement`). The simulation needs the press, which the held `JumpOrFlyUp` does not tell.
    Glide,
    /// Sent while the key of the accessory is held (`V` by default): it uses the accessory worn
    /// in the active slot (`accessories::ACTIVE_SLOT`). A grapple throws its hook on the press,
    /// holds while it is held and lets go on the release (`grapple`); a rune casts on the press
    /// (`ether`).
    UseAccessory,
    /// Sent while the slide and roll key is held (`Z` by default): pressed while sprinting on
    /// the ground it slides, which lasts while it is held, and pressed just before or after a
    /// hard landing it rolls (`movement`). Sneak never does either.
    SlideOrRoll,
    /// Sent while the right button is held with a staff in hand: the player traces a glyph
    /// (`spells`), its view held still, and the others see its staff raised.
    Trace,
    /// Sent while the key of the dampeners is held: a press of it turns the dampeners of the
    /// jetpack on or off (`space_moves`).
    ToggleDampeners,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Debug, Clone)]
pub struct PlayerSave {
    pub position: Vec3,
    pub camera_transform: Transform,
    pub is_flying: bool,
}

#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct PlayerSpawnEvent {
    pub id: PlayerId,
    pub name: String,
    pub data: PlayerSave,
    /// The skin the player wears, which the clients cut its model from.
    pub skin: PlayerSkin,
}

/// What the server sends a client of the players at one of its ticks, on the unreliable
/// snapshot channel (`STC_SNAPSHOT_CHANNEL`): a lost one is followed by the next tick's, never
/// sent again, and none holds back another. The others of a tick may be split over several
/// snapshots of that tick, the first carrying the client's own player.
#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct PlayerSnapshot {
    /// The server's real-time tick (`RealtimeTick`, 60 a second, which only ever grows, whatever
    /// `/time set` does to the day) these states are of: the others draw the players a little
    /// in the past, between the states of the ticks around it, and drop a state older than the
    /// last one.
    pub tick: u64,
    /// The player of this client, for its prediction; none in the snapshots of a tick but the
    /// first.
    pub own: Option<OwnMotion>,
    /// The other players in view that move, each at a rate that falls with its distance
    /// (`server::world::player_states`), at most `PLAYER_MOTIONS_PER_SNAPSHOT`.
    pub others: Vec<PlayerMotion>,
}

/// The most other players in one `PlayerSnapshot`: a snapshot stays within a packet or two,
/// and a lost packet loses only its own.
pub const PLAYER_MOTIONS_PER_SNAPSHOT: usize = 8;

impl PlayerSnapshot {
    /// The order the client takes the states of its own player in: by the last input the
    /// server simulated, then by the tick. An unreliable snapshot may come late, after a newer
    /// one, or twice: one not after the last taken is dropped, so that the acknowledgement and
    /// the state never go back. The input first, for a new session numbers its ticks anew.
    pub fn own_order(&self) -> Option<(u32, u64)> {
        self.own.map(|own| (own.last_ack_seq, self.tick))
    }
}

/// The state of the player of a client after the last of its inputs the server simulated.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct OwnMotion {
    /// The number of the last input of the player the server simulated
    /// (`PlayerFrameInput::seq`): the client's reconciliation is keyed by it, never by a clock.
    pub last_ack_seq: u32,
    /// The time of that input (`PlayerFrameInput::time_ms`).
    pub last_ack_time: u64,
    /// The real-time tick the server simulated that input at (`PlayerFrameInput::sim_tick`):
    /// the client stamps its next inputs from it, a tick a number (`movers`).
    pub last_ack_tick: u64,
    /// The input the last inventory sent to the client is after (`OwnInventory::seq`): while
    /// the client holds that one, its inventory is the server's after `applied_seq` too, the
    /// server sending it again whenever it changes.
    pub inventory_seq: u32,
    /// How many of the inputs up to `last_ack_seq` the server made up in a row, theirs not come
    /// in time (`server::network::input_queue`): what they did once, their inventory actions
    /// among it, waits for the next input it takes (`applied_seq`).
    pub inputs_made_up: u8,
    pub movement: MovementState,
    pub orientation: Quat,
    /// The hits the shield of the player parried (`Player::parries`): each one is heard.
    pub parries: u8,
    /// The fewest inputs of this client its queue on the server held when the last ticks took
    /// one, minus the depth the server aims at (`server::network::input_queue`): above 0 the
    /// client runs ahead of the server and slows its fixed clock down a little, below 0 it runs
    /// late and speeds it up, until its inputs arrive just ahead of the ticks that take them.
    pub input_buffer_margin: i8,
    /// The wait before the player places its next block (`Player::place_wait_ms`) after
    /// `last_ack_seq`, in ms (`place_wait_to_wire`): the client keeps the cadence of its
    /// placements on the server's.
    pub place_wait_ms: u16,
}

impl OwnMotion {
    /// The last input of the client whose every action the server's state holds: the inventory
    /// actions of the later ones are predicted still, those the server made up included.
    pub fn applied_seq(&self) -> u32 {
        self.last_ack_seq
            .saturating_sub(u32::from(self.inputs_made_up))
    }
}

/// `Player::place_wait_ms` on the wire (`OwnMotion::place_wait_ms`): `u16::MAX` is the wait
/// that only a release of the button ends.
pub fn place_wait_to_wire(ms: u64) -> u16 {
    u16::try_from(ms).unwrap_or(u16::MAX)
}

/// `place_wait_to_wire` read back.
pub fn place_wait_from_wire(ms: u16) -> u64 {
    if ms == u16::MAX {
        u64::MAX
    } else {
        u64::from(ms)
    }
}

/// Another player as a client draws it, at a tick of the server: where it is, the way it looks,
/// the count of its teleports and its pose (`RemotePose`). Not its whole `MovementState`: what
/// only its own client predicts (its waits, its rules, its fall, its rest on a portal) stays on
/// the server. Its inventory, its health and the rest are sent only when they change
/// (`PlayerStateView`).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct PlayerMotion {
    pub id: PlayerId,
    /// The middle of its box (`Player::position`).
    pub position: Vec3,
    /// The way it looks (`Player::camera_transform`), about 0.1° off.
    pub orientation: PackedRotation,
    /// How many times it was teleported (`Player::teleport_epoch`): a client draws it where it
    /// went at once, never sliding across, however near (a portal a block away).
    pub teleport_epoch: u16,
    pub pose: RemotePose,
}

impl PlayerMotion {
    /// How the other clients draw `player` at this tick.
    pub fn of(player: &Player) -> Self {
        Self {
            id: player.id,
            position: player.position,
            orientation: PackedRotation::of(player.camera_transform.rotation),
            teleport_epoch: player.teleport_epoch,
            pose: RemotePose::of(player),
        }
    }

    /// The movement state this tells, the fields not sent at their default: for the clients of
    /// the tests and the tools, which read the others as their states.
    pub fn movement(&self) -> MovementState {
        let pose = &self.pose;
        MovementState {
            position: self.position,
            velocity: pose.velocity,
            on_ground: pose.flags.has(PoseFlags::ON_GROUND),
            is_flying: pose.flags.has(PoseFlags::FLYING),
            is_sprinting: pose.flags.has(PoseFlags::SPRINTING),
            is_sneaking: pose.flags.has(PoseFlags::SNEAKING),
            is_swimming: pose.flags.has(PoseFlags::SWIMMING),
            is_gliding: pose.flags.has(PoseFlags::GLIDING),
            gravity: pose.gravity,
            footwork: pose.footwork,
            bow_draw_ms: pose.bow_draw_ms,
            combat: pose.combat,
            riding: pose.riding,
            fencing: pose.fencing,
            sitting: pose.sitting,
            sleeping: pose.sleeping,
            teleport_epoch: self.teleport_epoch,
            ..MovementState::default()
        }
    }
}

/// The flags of a player's pose in a `PlayerMotion`, one bit each.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone, Copy, Default)]
pub struct PoseFlags(pub u8);

impl PoseFlags {
    pub const ON_GROUND: u8 = 1;
    pub const FLYING: u8 = 1 << 1;
    pub const SPRINTING: u8 = 1 << 2;
    pub const SNEAKING: u8 = 1 << 3;
    pub const SWIMMING: u8 = 1 << 4;
    pub const GLIDING: u8 = 1 << 5;
    /// It swings its arm (`Player::is_swinging`): the others see it strike.
    pub const SWINGING: u8 = 1 << 6;
    /// It traces a glyph with its staff (`Spellbook::tracing`): the others see the staff raised.
    pub const TRACING: u8 = 1 << 7;

    pub fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }

    fn with(self, flag: u8, on: bool) -> Self {
        if on {
            Self(self.0 | flag)
        } else {
            Self(self.0 & !flag)
        }
    }
}

/// What the others draw of a player but its place: its flags, its gravity, its velocity, the
/// moves that show (the footwork, the guard, the bow drawn, the seat, the bed, the mount), and
/// what its hands do. A client draws it at the tick it draws the player at (`RemoteMotion`), so
/// that a swing, a crouch or a step is drawn where its body is, not ahead of it.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy, Default)]
pub struct RemotePose {
    pub flags: PoseFlags,
    /// `Player::gravity`, which its body lies along.
    pub gravity: Gravity,
    pub velocity: Vec3,
    /// `Player::footwork`: the roll, the slide, the mantle, the wall-kick, the hook, the cable.
    pub footwork: Footwork,
    /// `Player::bow_draw_ms`: the bow drawn.
    pub bow_draw_ms: u32,
    /// `Player::combat`: which blows its swing draws.
    pub combat: CombatStyle,
    /// `Player::riding`: seated on its mount.
    pub riding: Option<Riding>,
    /// `Player::fencing`: the guard, the charge and the wind-up.
    pub fencing: Fencing,
    /// `Player::sitting`: seated on a chair.
    pub sitting: Option<Seat>,
    /// `Player::sleeping`: lying in its bed.
    pub sleeping: Option<Rest>,
    /// How long the player has been eating (`Player::eat_ms`): the food at its mouth, munched.
    pub eat_ms: u32,
    /// The hits the shield of the player parried (`Player::parries`): each one is heard.
    pub parries: u8,
    /// How many times each hand of the player was used (`Player::hand_uses`): the hand used
    /// swings.
    pub hand_uses: HandUses,
}

impl RemotePose {
    pub fn of(player: &Player) -> Self {
        let flags = PoseFlags::default()
            .with(PoseFlags::ON_GROUND, player.on_ground)
            .with(PoseFlags::FLYING, player.is_flying)
            .with(PoseFlags::SPRINTING, player.is_sprinting)
            .with(PoseFlags::SNEAKING, player.is_sneaking)
            .with(PoseFlags::SWIMMING, player.is_swimming)
            .with(PoseFlags::GLIDING, player.is_gliding)
            .with(PoseFlags::SWINGING, player.is_swinging)
            .with(PoseFlags::TRACING, player.spellbook.tracing);
        Self {
            flags,
            gravity: player.gravity,
            velocity: player.velocity,
            footwork: player.footwork,
            bow_draw_ms: player.bow_draw_ms,
            combat: player.combat,
            riding: player.riding,
            fencing: player.fencing,
            sitting: player.sitting,
            sleeping: player.sleeping,
            eat_ms: player.eat_ms,
            parries: player.parries,
            hand_uses: player.hand_uses,
        }
    }

    /// Puts this pose on `player`, a player another client draws: what its model, its sounds and
    /// its effects read of it. Its place and the way it looks are left as they are.
    pub fn apply(&self, player: &mut Player) {
        let flags = self.flags;
        player.on_ground = flags.has(PoseFlags::ON_GROUND);
        player.is_flying = flags.has(PoseFlags::FLYING);
        player.is_sprinting = flags.has(PoseFlags::SPRINTING);
        player.is_sneaking = flags.has(PoseFlags::SNEAKING);
        player.is_swimming = flags.has(PoseFlags::SWIMMING);
        player.is_gliding = flags.has(PoseFlags::GLIDING);
        player.is_swinging = flags.has(PoseFlags::SWINGING);
        player.spellbook.tracing = flags.has(PoseFlags::TRACING);
        player.gravity = self.gravity;
        player.velocity = self.velocity;
        player.footwork = self.footwork;
        player.bow_draw_ms = self.bow_draw_ms;
        player.combat = self.combat;
        player.riding = self.riding;
        player.fencing = self.fencing;
        player.sitting = self.sitting;
        player.sleeping = self.sleeping;
        player.eat_ms = self.eat_ms;
        player.parries = self.parries;
        player.hand_uses = self.hand_uses;
    }
}

/// What every client sees of a player that changes now and then, sent to each on the gameplay
/// channel when it changed, and when either of them joins.
#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct PlayerStateView {
    pub id: PlayerId,
    pub health: u32,
    pub game_mode: GameMode,
    /// What killed the player, while it is dead.
    pub death_cause: Option<DeathCause>,
    /// The item in the player's hand, from its selected hotbar slot (`Inventory::in_hand`): the
    /// others see it held, and its glint when it is enchanted.
    pub held: Option<Held>,
    /// The armour the player wears (`Inventory::worn`): the others see it on its model.
    pub worn: WornArmour,
    /// The accessories the player wears in its open passive slots (`Inventory::worn_passives`):
    /// the others see them on its model.
    pub passives: WornPassives,
    /// The species of the wings the player wears on its back (`Inventory::wings`): the others
    /// see them on its model.
    pub wings: Option<crate::players::wings::WingKind>,
    /// Whether the player wears a cape on its back (`Inventory::cape`): the others see it on its
    /// model, spread while it holds a fall (`Footwork::caped`).
    pub cape: bool,
    /// The item in the player's off hand (`Inventory::off_hand`): the others see it held in the
    /// left hand, and a torch there lights around it.
    pub off_hand: Option<Held>,
}

/// The inventory of the player of a client, and what the chest or the furnace it has open
/// holds, sent to it alone on the gameplay channel when they changed, and when it joins.
#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct OwnInventory {
    /// The last input of the player whose actions the inventory holds
    /// (`OwnMotion::applied_seq`): the client replays on it the inventory actions of its inputs
    /// after it.
    pub seq: u32,
    pub inventory: Inventory,
    /// What the chest `inventory.open_chest` holds, or the chest on the back of the mount
    /// `inventory.open_pack`. Boxed, as it is larger than every other message.
    pub open_chest: Option<Box<Container>>,
    /// What the other half of a large chest holds, when `inventory.open_chest` is one half of
    /// it (`container::large_chest`), as `open_chest`.
    pub open_chest_half: Option<Box<Container>>,
    /// What the furnace `inventory.open_furnace` holds, as `open_chest`.
    pub open_furnace: Option<Box<Furnace>>,
}

/// What the HUD of the player of a client shows of its body, sent to it alone on the gameplay
/// channel when it changed (the effects when a second of one goes), and when it joins.
#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone, Default)]
pub struct OwnVitals {
    /// The ticks of air the player has left (`Player::air`).
    pub air: u16,
    /// The ticks of air in the bottle of its space suit (`Player::bottle`), for its gauge.
    pub bottle: u32,
    /// The food of the player (`Player::food`): the client's prediction refuses the sprint
    /// with it as the server does.
    pub food: u8,
    /// The levels of the player (`Player::experience`), for its bar.
    pub experience: Experience,
    /// The ticks the player has left to burn (`Player::burning_ticks`).
    pub burning_ticks: u16,
    /// The status effects on the player (`Player::effects`), which its HUD shows.
    pub effects: StatusEffects,
}

/// A blow of a player on another that landed, or that a defence stopped (parried, dodged,
/// shielded: no blow the server judged is ever silent, `melee::StruckKind`), or what the throw of
/// such a blow ended in (a wall splat, a tech), sent to the players within `STRUCK_SEEN` blocks of
/// the target: they show it on the target.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct PlayerStruck {
    pub striker: PlayerId,
    pub target: PlayerId,
    pub kind: crate::players::melee::StruckKind,
    /// The middle of the target's box when it was struck.
    pub at: Vec3,
}

/// How far from the target a player is told of a blow (`PlayerStruck`), in blocks.
pub const STRUCK_SEEN: f32 = 64.0;

/// A player died: the clients within `SLAIN_SEEN` blocks draw it bursting where it was
/// (`client::player::burst`), whatever killed it and wherever it comes back.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct PlayerSlain {
    pub id: PlayerId,
    /// The middle of its box when it died.
    pub at: Vec3,
    /// The way it faced, about the vertical, in radians (`Look::yaw`).
    pub yaw: f32,
    /// The height of its box, in blocks.
    pub height: f32,
}

/// How far from a player who died the others are told of it (`PlayerSlain`), in blocks.
pub const SLAIN_SEEN: f32 = 96.0;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PlayerFrameInput {
    /// The number of the input, from 1, one more for each input the client simulates (`InputSeq`
    /// of `docs/rfcs/netcode-v2.md`): the server drops one not after the last it simulated, and
    /// acknowledges by it (`OwnMotion::last_ack_seq`). 0 for an input of no client (a
    /// bot's, a test's), which is never dropped.
    pub seq: u32,
    pub time_ms: u64,
    pub delta_ms: u64,
    pub inputs: HashSet<NetworkAction>,
    pub camera: Transform,
    pub hotbar_slot: u32,
    pub view_mode: ViewMode,
    pub inventory_actions: Vec<InventoryAction>,
    /// The spell cast in this input, if any (`spells`).
    pub cast: Option<crate::players::spells::SpellCast>,
    /// The real-time tick of the server (`RealtimeTick`), with its fraction, the client drew the
    /// other players at in the frame that ran the step of this input (`RemoteClock::render_tick`):
    /// the server judges a blow on one of them where the striker saw it, taken back to the
    /// moment of the click by `subtick_frac` (`server::world::simulation::action_remote_tick`),
    /// within a limit (`server::mob::rewind`). None before the first update.
    pub remote_tick: Option<f64>,
    /// The real-time tick of the server (`RealtimeTick`) this input is simulated at, as its
    /// client predicts it: the movers (`world::movers`) push and stop the player where they are
    /// at that tick, on the client and on the server alike. The server takes the client's word
    /// within `movers::MAX_SIM_TICK_DRIFT` of its own tick (`movers::resolve_sim_tick`), and its own tick for an input without one
    /// (a bot's, a test's, one of a client that has no state of the server yet). None before
    /// the client knows the server's ticks.
    pub sim_tick: Option<u64>,
    /// When, within the fixed step of this input, its first instant action happened (a click, a
    /// jump or glide press, a slide, an accessory press), in 256ths of the step from the step
    /// before (`docs/rfcs/netcode-v2.md`, §1, sub-tick): the client samples the keys and the
    /// mouse at every frame and simulates at the fixed rate, and tells where between two steps
    /// the frame that saw the action ran. 0 without one. The movement is integrated per whole
    /// step; the server judges a blow `1 - subtick_frac / 256` of a tick before `remote_tick`.
    pub subtick_frac: u8,
    /// How far behind the server the client drew the others in the frame that ran the step of
    /// this input (`RemoteClock::interpolation_delay_secs`), in ms: it grows with the jitter of
    /// the network, and the cap of the rewind of its blows counts it
    /// (`server::mob::rewind::rewind_cap_secs`), within the bounds of the client's. 0 for an
    /// input of no client, which is taken as the least delay.
    pub interpolation_ms: u8,
    /// The cell whose block the client's prediction of this input changed (broke, placed,
    /// poured into...), if any: the server restates it once it simulated the input, whatever it
    /// did there (`docs/rfcs/netcode-v2.md`, §5), so that the client's ledger of its predicted
    /// edits (`BlockPredictionLedger`) settles it with the block updates that acknowledge the
    /// input (`BlockUpdates::ack_input_seq`): no predicted block outlives its acknowledgement.
    pub predicted_block: Option<IVec3>,
    /// The vehicle the client drew its player aboard, or near enough to board it, as it drew it
    /// (`vehicles::aboard::frame_for`): the move aboard is made with this pose on both sides
    /// (`vehicles::aboard::checked_frame`).
    pub deck_frame: Option<crate::vehicles::aboard::DeckFrame>,
    /// What the pilot of a ship flown as in space asks of it beside its keys; none in the air
    /// and out of a helm (`vehicles::flight::in_space`).
    pub flight: Option<crate::vehicles::flight::Flight>,
    /// Client only: the state it predicted after this input.
    #[serde(skip)]
    pub predicted: MovementState,
    /// Client only: what its prediction used up of the inventory (`consumption`), replayed on
    /// each inventory of the server until the server acknowledges the input.
    #[serde(skip)]
    pub consumed: Vec<crate::players::consumption::Consumption>,
    /// Client only: the wait before the next block placed (`Player::place_wait_ms`) its
    /// prediction left after this input, on the last step of a frame, the one its clicks are
    /// predicted on; checked against the server's (`OwnMotion::place_wait_ms`).
    #[serde(skip)]
    pub predicted_place_wait: Option<u64>,
}

impl PlayerFrameInput {
    pub fn is_pressed(&self, action: NetworkAction) -> bool {
        self.inputs.contains(&action)
    }
}
