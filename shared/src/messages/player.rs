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

#[derive(Message, Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct PlayerUpdateEvent {
    pub id: PlayerId,
    /// The state of the player once the server has simulated the input `last_ack_time`.
    pub movement: MovementState,
    pub orientation: Quat,
    /// The server's tick this state is of: the others draw the player a little in the past,
    /// between the states of the ticks around it, and drop a state older than the last one.
    pub tick: u64,
    pub last_ack_time: u64,
    /// The number of the last input of the player the server simulated
    /// (`PlayerFrameInput::seq`): the client's reconciliation is keyed by it, never by a clock.
    pub last_ack_seq: u32,
    /// The inventory of the player, sent to that player only: the others never show it.
    pub inventory: Option<Inventory>,
    /// What the chest `inventory.open_chest` holds once the server has simulated the input
    /// `last_ack_time`: the client takes it with the inventory. Boxed, as it is larger than
    /// every other message. Sent to that player only, as the inventory.
    pub open_chest: Option<Box<Container>>,
    /// What the other half of a large chest holds, when `inventory.open_chest` is one half of
    /// it (`container::large_chest`), as `open_chest`.
    pub open_chest_half: Option<Box<Container>>,
    /// What the furnace `inventory.open_furnace` holds once the server has simulated the input
    /// `last_ack_time`, as `open_chest`, and boxed for the same reason.
    pub open_furnace: Option<Box<Furnace>>,
    pub health: u32,
    /// The ticks of air the player has left (`Player::air`).
    pub air: u16,
    /// The food of the player (`Player::food`): the client's prediction refuses the sprint
    /// with it as the server does.
    pub food: u8,
    /// The levels of the player (`Player::experience`), for its bar.
    pub experience: Experience,
    /// The ticks the player has left to burn (`Player::burning_ticks`).
    pub burning_ticks: u16,
    pub game_mode: GameMode,
    /// What killed the player, while it is dead.
    pub death_cause: Option<DeathCause>,
    /// Whether the player swings its arm (`Player::is_swinging`): the others see it strike.
    pub swinging: bool,
    /// How long the player has been eating (`Player::eat_ms`): the others see the food at its
    /// mouth and hear it munch.
    pub eat_ms: u32,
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
    /// The status effects on the player (`Player::effects`), which its HUD shows.
    pub effects: StatusEffects,
    /// The hits the shield of the player parried (`Player::parries`): each one is heard.
    pub parries: u8,
    /// How many times each hand of the player was used (`Player::hand_uses`): the others see
    /// the hand used swing.
    pub hand_uses: crate::players::hands::HandUses,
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
    /// acknowledges by it (`PlayerUpdateEvent::last_ack_seq`). 0 for an input of no client (a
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
    /// The tick of the server, with its fraction, the client drew the other players at in this
    /// input (`RemoteClock::render_tick`): the server judges a blow on one of them where the
    /// striker saw it, within a limit (`server::mob::rewind`). None before the first update.
    pub remote_tick: Option<f64>,
    /// Client only: the state it predicted after this input.
    #[serde(skip)]
    pub predicted: MovementState,
}

impl PlayerFrameInput {
    pub fn is_pressed(&self, action: NetworkAction) -> bool {
        self.inputs.contains(&action)
    }
}
