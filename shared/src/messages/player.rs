use bevy::prelude::*;
use bevy_platform::collections::HashSet;
use serde::{Deserialize, Serialize};

use super::PlayerId;
use crate::players::accessories::WornPassives;
use crate::players::armour::WornArmour;
use crate::players::effects::StatusEffects;
use crate::players::experience::Experience;
use crate::players::game_mode::{DeathCause, GameMode};
use crate::players::skin::PlayerSkin;
use crate::players::{inventory::InventoryAction, Held, Inventory, MovementState, ViewMode};
use crate::world::{Container, Furnace};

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
    /// The input the last inventory sent to the client is after (`OwnInventory::seq`): while
    /// the client holds that one, its inventory is the server's after `last_ack_seq` too, the
    /// server sending it again whenever it changes.
    pub inventory_seq: u32,
    pub movement: MovementState,
    pub orientation: Quat,
    /// The hits the shield of the player parried (`Player::parries`): each one is heard.
    pub parries: u8,
    /// How many inputs of this client its queue on the server held when the tick took one,
    /// minus the depth the server aims at (`server::network::input_queue`): above 0 the client
    /// runs ahead of the server and slows its fixed clock down a little, below 0 it runs late and
    /// speeds it up, until its inputs arrive just ahead of the ticks that take them.
    pub input_buffer_margin: i8,
}

/// Another player as a client draws it: where it is, how it moves and its pose, which its
/// `MovementState` holds (the guard, the footwork, the seat, the bow drawn...), and what its
/// hands do. Its inventory, its health and the rest are sent only when they change
/// (`PlayerStateView`).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct PlayerMotion {
    pub id: PlayerId,
    pub movement: MovementState,
    pub orientation: Quat,
    /// Whether the player swings its arm (`Player::is_swinging`): the others see it strike.
    pub swinging: bool,
    /// How long the player has been eating (`Player::eat_ms`): the others see the food at its
    /// mouth and hear it munch.
    pub eat_ms: u32,
    /// The hits the shield of the player parried (`Player::parries`): each one is heard.
    pub parries: u8,
    /// How many times each hand of the player was used (`Player::hand_uses`): the others see
    /// the hand used swing.
    pub hand_uses: crate::players::hands::HandUses,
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
    /// The last input of the player the server had simulated (`PlayerFrameInput::seq`): the
    /// client replays on it the inventory actions of its inputs after it.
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

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PlayerFrameInput {
    /// The number of the input, from 1, one more for each input the client simulates (`InputSeq`
    /// of `docs/design/netcode-v2.md`): the server drops one not after the last it simulated, and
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
    /// When, within the fixed step of this input, its first instant action happened (a click, a
    /// jump or glide press, a slide, an accessory press), in 256ths of the step from the step
    /// before (`docs/design/netcode-v2.md`, §1, sub-tick): the client samples the keys and the
    /// mouse at every frame and simulates at the fixed rate, and tells where between two steps
    /// the frame that saw the action ran. 0 without one. The movement is integrated per whole
    /// step; the server judges a blow `1 - subtick_frac / 256` of a tick before `remote_tick`.
    pub subtick_frac: u8,
    /// Client only: the state it predicted after this input.
    #[serde(skip)]
    pub predicted: MovementState,
}

impl PlayerFrameInput {
    pub fn is_pressed(&self, action: NetworkAction) -> bool {
        self.inputs.contains(&action)
    }
}
