use std::collections::BTreeMap;
use std::ops::Range;

use bevy::{
    math::{IVec3, Quat, Vec2, Vec3, Vec3Swizzles},
    prelude::{Component, Resource, Transform},
};
use bevy_platform::collections::HashMap;
use serde::{Deserialize, Serialize};

use super::air::{full_air, full_bottle, MAX_AIR, MAX_BOTTLE};
use super::constants::{DRAG_MS, DRIFT_WEIGHT, GRAVITY};
use super::effects::StatusEffects;
use super::experience::Experience;
use super::game_mode::{
    DamageSource, DeathCause, GameMode, INVULNERABILITY_TICKS, MAX_HEALTH, THROWN_OFF_TICKS,
};
use super::hunger::{
    full_food, respawn_saturation, DAMAGE_EXHAUSTION, MAX_FOOD, RESPAWN_SATURATION,
};
use super::movement::Footwork;
use super::progress::Progress;
use super::riding::Riding;
use super::skin::PlayerSkin;
use crate::{
    gravity::Gravity,
    messages::PlayerId,
    world::{
        cartography::Waypoints, power::PowerKind, CombatStyle, ForbiddenMoves, ItemId, ItemStack,
        ItemType, MobKind, Passer, PortalRest,
    },
    HOTBAR_SLOTS, MAX_INVENTORY_SLOTS,
};

/// What a player holds in its hand, as the others see it: the item, and whether it is enchanted,
/// which shows on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Held {
    pub item: ItemId,
    pub enchanted: bool,
}

#[derive(Debug, Resource, Clone, Serialize, Deserialize, PartialEq)]
pub struct Inventory {
    pub inner: HashMap<u32, ItemStack>,
    /// The stack held by the cursor while the inventory is open.
    #[serde(default)]
    pub floating: Option<ItemStack>,
    /// The crafting table the player is using, if any.
    #[serde(default)]
    pub open_table: Option<IVec3>,
    /// The chest the player is using, if any. Never at the same time as a table.
    #[serde(default)]
    pub open_chest: Option<IVec3>,
    /// The furnace, lit or out, the player is using, if any. Never at the same time as a table
    /// or a chest.
    #[serde(default)]
    pub open_furnace: Option<IVec3>,
    /// The engraving table the player is using, if any. Never at the same time as another block.
    #[serde(default)]
    pub open_engraver: Option<IVec3>,
    /// The anvil the player is using, if any. Never at the same time as another block.
    #[serde(default)]
    pub open_anvil: Option<IVec3>,
    /// The donkey or the mule whose chest the player has open, if any: its slots are those of
    /// a chest. Never at the same time as a block.
    #[serde(default)]
    pub open_pack: Option<crate::world::MobId>,
    /// Whether the furnace lent to the inventory while an action applies is an alembic, whose
    /// output takes a vial (`inventory::OpenContents::Alembic`). Never sent nor saved.
    #[serde(skip)]
    pub alembic_lent: bool,
    /// Whether the furnace lent to the inventory is a generator's, whose fuel slot alone is
    /// used, or an induction furnace's, which has no fuel (`inventory::OpenContents`). Never
    /// sent nor saved.
    #[serde(skip)]
    pub power_lent: Option<PowerKind>,
    /// Whether the furnace lent to the inventory is an air generator's, whose fuel slot takes
    /// ice (`inventory::OpenContents::AirGenerator`). Never sent nor saved.
    #[serde(skip)]
    pub air_lent: bool,
    /// The harness buckles the player used, each a distinct item: each opens one more passive
    /// accessory slot for good (`Inventory::open_passives`). Saved and sent with the inventory,
    /// kept at death. Saves from before them have none.
    #[serde(default)]
    pub buckles: Vec<ItemId>,
    /// The accessories a game lent the player, which locks its accessory slots, and its own
    /// set aside meanwhile (`accessories::AccessoryLoan`). Sent with the inventory; a save holds
    /// the player's own instead (`Inventory::unlock_accessories`).
    #[serde(default)]
    pub loan: Option<super::accessories::AccessoryLoan>,
    /// Whether the player is in Creative while an action applies, where every passive slot is
    /// open (`accessories`). Never sent nor saved.
    #[serde(skip)]
    pub in_creative: bool,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            inner: HashMap::new(),
            floating: None,
            open_table: None,
            open_chest: None,
            open_furnace: None,
            open_engraver: None,
            open_anvil: None,
            open_pack: None,
            alembic_lent: false,
            power_lent: None,
            air_lent: false,
            buckles: Vec::new(),
            loan: None,
            in_creative: false,
        }
    }

    /// Closes the table, the chest, the furnace, the engraving table or the anvil the player is
    /// using.
    pub fn close_blocks(&mut self) {
        self.open_anvil = None;
        self.open_table = None;
        self.open_chest = None;
        self.open_furnace = None;
        self.open_engraver = None;
        self.open_pack = None;
    }

    /// Takes out of the inventory what a death drops, in slot order: every slot but the
    /// accessories' (`accessories::accessory_slots`), which are kept.
    pub fn take_dropped_at_death(&mut self) -> Vec<ItemStack> {
        let kept = super::accessories::accessory_slots();
        let mut slots: Vec<_> = self
            .inner
            .extract_if(|slot, _| !kept.contains(slot))
            .collect();
        slots.sort_unstable_by_key(|&(slot, _)| slot);
        slots.into_iter().map(|(_, stack)| stack).collect()
    }

    /// Whether the player has the slots of a chest open: a chest, a barrel, or the chest on the
    /// back of a donkey or a mule.
    pub fn has_chest_open(&self) -> bool {
        self.open_chest.is_some() || self.open_pack.is_some()
    }

    /// What a player holds in its hand with the hotbar slot `slot` selected: the item of that
    /// slot, none when it is empty or when `slot` is not one of the hotbar's.
    pub fn in_hand(&self, slot: u32) -> Option<Held> {
        if slot >= HOTBAR_SLOTS {
            return None;
        }
        self.inner.get(&slot).map(|stack| Held {
            item: stack.item_id,
            enchanted: stack.is_enchanted(),
        })
    }

    /// What a player holds in its off hand, the left one (`inventory::OFFHAND_SLOT`).
    pub fn off_hand(&self) -> Option<Held> {
        self.inner
            .get(&super::inventory::OFFHAND_SLOT)
            .map(|stack| Held {
                item: stack.item_id,
                enchanted: stack.is_enchanted(),
            })
    }

    /// Adds `stack` to the inventory: first on the stacks of the same item, then in empty slots,
    /// in slot order. Returns how many items did not fit, for the caller to drop at the feet of
    /// the player.
    pub fn add_item_to_inventory(&mut self, stack: ItemStack) -> u32 {
        self.add_item_to_range(stack, 0..MAX_INVENTORY_SLOTS)
    }

    /// Adds `stack` to the slots of `range`: first on stacks of the same item, then in empty
    /// slots, in slot order. Returns how many items did not fit.
    pub fn add_item_to_range(&mut self, mut stack: ItemStack, range: Range<u32>) -> u32 {
        let max_stack = stack.item_id.get_max_stack();
        for tops_up in [true, false] {
            for slot in range.clone() {
                if stack.nb == 0 {
                    return 0;
                }
                let matches = match self.inner.get(&slot) {
                    Some(held) => tops_up && held.item_id == stack.item_id,
                    None => !tops_up,
                };
                if !matches {
                    continue;
                }
                let held = self.inner.get(&slot).map_or(0, |held| held.nb);
                let added = stack.nb.min(max_stack.saturating_sub(held));
                if added > 0 {
                    self.inner.insert(
                        slot,
                        ItemStack {
                            nb: held + added,
                            ..stack
                        },
                    );
                    stack.nb -= added;
                }
            }
        }
        stack.nb
    }

    /// Add items to stack at specified position\
    /// Stacks cannot exceed the item's `get_max_stack()` number of items\
    /// Returns number of items really added to the stack
    pub fn add_item_to_stack(
        &mut self,
        stack: u32,
        mut nb: u32,
        id: ItemId,
        item_type: ItemType,
    ) -> u32 {
        let item_option = self.inner.get(&stack);
        let mut new_item = ItemStack {
            item_id: id,
            nb,
            item_type,
        };

        if let Some(item) = item_option {
            if nb + item.nb > item.item_id.get_max_stack() {
                nb = item.item_id.get_max_stack() - item.nb;
            }
            // The stack keeps its own type: a tool its wear
            new_item = ItemStack {
                nb: nb + item.nb,
                ..*item
            };
        }
        self.inner.insert(stack, new_item);
        nb
    }

    /// Adds `wear` to the tool in `slot`. A tool worn down to its durability breaks: it leaves
    /// the slot, and `true` is returned. Anything else in the slot is left alone.
    pub fn wear_tool(&mut self, slot: u32, wear: u32) -> bool {
        let Some(stack) = self.inner.get_mut(&slot) else {
            return false;
        };
        let (Some(durability), Some(worn)) = (stack.durability(), stack.item_type.wear()) else {
            return false;
        };
        let worn = worn.saturating_add(wear);
        if worn < durability {
            stack.item_type = stack.item_type.with_wear(worn);
            return false;
        }
        self.inner.remove(&slot);
        true
    }

    /// Removes items from stack at specified position\
    /// Stacks cannot have < 0 number of items\
    /// Returns number of items really removed from the stack
    pub fn remove_item_from_stack(&mut self, stack: u32, mut nb: u32) -> u32 {
        let item_option = self.inner.get(&stack);

        if let Some(&item) = item_option {
            if nb >= item.nb {
                nb = item.nb;
                self.inner.remove(&stack);
            } else {
                self.inner.insert(
                    stack,
                    ItemStack {
                        item_id: item.item_id,
                        nb: item.nb - nb,
                        item_type: item.item_type,
                    },
                );
            }
            return nb;
        }
        0
    }
}

#[derive(Component, Clone, Serialize, Deserialize, Debug)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub position: Vec3,
    pub camera_transform: Transform,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub is_flying: bool,
    #[serde(default)]
    pub is_sprinting: bool,
    #[serde(default)]
    pub is_sneaking: bool,
    #[serde(default)]
    pub is_swimming: bool,
    /// Whether the player glides on the elytra it wears (`movement`): it opened them with the
    /// jump key in the air, and they fold on landing or in a liquid.
    #[serde(default)]
    pub is_gliding: bool,
    /// The moves the rules of the world forbid (`WorldRules::forbidden_moves`), which the
    /// server sets before each input. Part of the `MovementState`, so that the client predicts
    /// them. Not saved.
    #[serde(skip)]
    pub forbidden_moves: ForbiddenMoves,
    /// Whether a thunderstorm rages over the player, which charges the Storm Wings
    /// (`wings::charge_in_storm`): the server sets it before each input from its weather. Part
    /// of the `MovementState`. Not saved.
    #[serde(skip)]
    pub in_storm: bool,
    /// The zipline post a zipline cable in the hand was first used on, or the power pole a wire
    /// spool was, which the next post or pole it is used on is strung to (`players::blocks`). Not
    /// saved.
    #[serde(skip)]
    pub cable_from: Option<IVec3>,
    /// Blocks fallen since the player last stood on the ground, swam or flew.
    #[serde(default)]
    pub fall_distance: f32,
    /// Where the gravity pulls the player (`movement`): it walks on the face of the blocks on
    /// that side, its box lying along it. Part of the `MovementState`; saved, so that the box of
    /// a player saved on a wall stays out of it. Change it with `Player::set_gravity`.
    #[serde(default)]
    pub gravity: Gravity,
    /// How strongly the gravity pulls the player, as a share of the world's
    /// (`constants::GRAVITY`): 1 in the world, 0 in a weightless zone, where it drifts
    /// (`Player::drifts`). The simulation derives it from the map at each input
    /// (`movement::weight_at`), on the client and the server alike, never from the client: not
    /// part of the `MovementState`, not saved.
    #[serde(skip, default = "full_weight")]
    pub weight: f32,
    #[serde(default)]
    pub game_mode: GameMode,
    /// The mode `/spectator` took the player out of, which it gives back. Not saved: a
    /// spectator loaded back goes back to creative.
    #[serde(skip)]
    pub mode_before_spectator: Option<GameMode>,
    /// From 0, dead, to `MAX_HEALTH`. Only the server changes it.
    #[serde(default = "full_health")]
    pub health: u32,
    /// The hundredths of a point of health the armour let through and no hit has taken yet,
    /// below 100: see `Player::absorb`. Not saved.
    #[serde(skip)]
    pub armour_carry: u32,
    /// What killed the player, while it is dead.
    #[serde(default)]
    pub death_cause: Option<DeathCause>,
    /// From 0, starving, to `MAX_FOOD`. Only the server changes it, but the client predicts
    /// what it eats.
    #[serde(default = "full_food")]
    pub food: u8,
    /// What the efforts take before the food, never above it. The server's only.
    #[serde(default = "respawn_saturation")]
    pub saturation: f32,
    /// The efforts since the last point of saturation or food taken, below `EXHAUSTION_WRAP`.
    /// The server's only.
    #[serde(default)]
    pub exhaustion: f32,
    /// The levels of the player. Only the server changes them. Saves from before them have none.
    #[serde(default)]
    pub experience: Experience,
    /// What the player achieved. The server's only, which tells the client of it. Saves from
    /// before it have none.
    #[serde(default = "Progress::of_an_old_save")]
    pub progress: Progress,
    /// Where the player died, what it found and the places it named (`cartography`). Saves
    /// from before them have none.
    #[serde(default)]
    pub waypoints: Waypoints,
    /// Its reputation with the villages and the orders it took (`orders`). The server's only;
    /// saves from before them have none.
    #[serde(default)]
    pub village: crate::world::orders::Standing,
    pub inventory: Inventory,
    pub height: f32,
    pub width: f32,
    pub last_input_processed: u64,
    /// The number of the last input of the player simulated (`PlayerFrameInput::seq`), which
    /// the server acknowledges (`OwnMotion::last_ack_seq`); an input numbered at or below
    /// it is a copy, dropped. 0 before the first numbered input. Not saved: a client numbers the
    /// inputs of each session from 1.
    #[serde(skip)]
    pub last_input_seq: u32,
    /// The real-time tick the server simulated that input at (`PlayerFrameInput::sim_tick`).
    #[serde(skip)]
    pub last_input_tick: u64,
    /// Time the left button was held that did not add up to a mining hit yet, in ms.
    #[serde(skip)]
    pub mining_carry_ms: u64,
    /// The block the player's last mining hits went to, and the part of a step of its
    /// crack (`ChunkMap::crack`) they did beyond the steps it took, in hits: a block of `n` hits
    /// takes `BREAK_PROGRESS_FULL` steps in `n` hits, whether `n` is above or below it.
    #[serde(skip)]
    pub mining_at: Option<IVec3>,
    #[serde(skip)]
    pub mining_carry_steps: u32,
    /// Time the left button must still be held before its hits count again, in ms: the pause
    /// after a fire put out (`players::blocks::BREAK_DELAY_MS`). Releasing it drops the wait.
    #[serde(skip)]
    pub mining_wait_ms: u64,
    /// Time the right button must still be held before the next block is placed, in ms.
    #[serde(skip)]
    pub place_wait_ms: u64,
    /// How long the player has been eating the food of its hotbar slot `eat_slot`, in ms of the
    /// right button held (`hunger::EAT_MS`); 0 while it eats nothing. Sent to the others, who
    /// see and hear it eat. Not saved.
    #[serde(skip)]
    pub eat_ms: u32,
    /// The hotbar slot of the food being eaten: another slot starts over. Not saved.
    #[serde(skip)]
    pub eat_slot: u32,
    /// Whether the left and the right button were down in the previous input: the portal gun
    /// shoots once per press.
    #[serde(skip)]
    pub portal_triggers_held: [bool; 2],
    /// The floor portal the player came out of too slowly to leave, and rests on: it does not
    /// take the player back until it has left it (`Portals::still_resting`). Not saved, as the
    /// portals.
    #[serde(skip)]
    pub portal_rest: Option<PortalRest>,
    /// Ticks left during which a hit is ignored, but from the sources that pierce it.
    #[serde(skip)]
    pub invulnerable_ticks: u32,
    /// The kind of the mob that hit the player last, and the ticks left during which a deadly
    /// fall is put on it.
    #[serde(skip)]
    pub last_mob_hit: Option<(MobKind, u32)>,
    /// Where the player died, the middle of its box, until the server told the clients
    /// (`messages::PlayerSlain`), which draw it bursting there. Kept apart from its position, as
    /// a game may bring it back elsewhere within the tick.
    #[serde(skip)]
    pub slain_at: Option<Vec3>,
    /// The ticks of air left, up to `MAX_AIR`, while the eyes are in a liquid. Not saved: a
    /// player who joins breathes.
    #[serde(skip, default = "full_air")]
    pub air: u16,
    /// The ticks spent with no air left since the last hit of drowning.
    #[serde(skip)]
    pub drowning_ticks: u16,
    /// The ticks of air in the bottle of the space suit, up to `MAX_BOTTLE` (`air`): the suit
    /// carries it, but the player keeps it while a piece is off. Saved; saves from before it
    /// have a full one.
    #[serde(default = "full_bottle")]
    pub bottle: u32,
    /// The ticks the player has left to burn, set by a fire it touches. Not saved.
    #[serde(skip)]
    pub burning_ticks: u16,
    /// The ticks to the next hit of a burning player: it is hit when they reach 0.
    #[serde(skip)]
    pub fire_damage_wait: u16,
    /// The ticks to the next hit of lava while the player is in it: it is hit when they reach 0.
    #[serde(skip)]
    pub lava_damage_wait: u16,
    /// The time left, in ms of input, during which a Drowner drags the player down
    /// (`Player::drag`). Part of the `MovementState`. Not saved.
    #[serde(skip)]
    pub dragged_ms: u32,
    /// The timing windows and the states of the moves: coyote time, jump buffer, roll, slide,
    /// mantle, wall-kicks (`movement::Footwork`).
    /// Part of the `MovementState`. Not saved.
    #[serde(skip)]
    pub footwork: Footwork,
    /// How long the player has drawn its bow, in ms (`bow::draw_bow`). Part of the
    /// `MovementState`, as it slows the player. Not saved.
    #[serde(skip)]
    pub bow_draw_ms: u32,
    /// How long the player still waits before it throws another rift pearl, in ms of input
    /// (`world::pearl`). Part of the `MovementState`, so that the client predicts the throws
    /// the server makes. Not saved.
    #[serde(skip)]
    pub pearl_wait_ms: u32,
    /// How long a throw of a rift pearl makes the player wait, in ms: the server sets it from
    /// `WorldRules::rift_pearl_cooldown` before each input. Part of the `MovementState`. Not
    /// saved.
    #[serde(skip, default = "pearl_cooldown_ms")]
    pub pearl_cooldown_ms: u32,
    /// How the player fights (`WorldRules::combat`): the server sets it before each input.
    /// Part of the `MovementState`, so that the client predicts its blows by it. Not saved.
    #[serde(skip)]
    pub combat: CombatStyle,
    /// Whether the left button was down in the last input: the player swings its arm, at a
    /// block or at the air. Sent to the others with each update, not saved.
    #[serde(skip)]
    pub is_swinging: bool,
    /// The hotbar slot selected in the last input, whose item the player holds in its hand
    /// (`Inventory::in_hand`): the others see it. Not saved.
    #[serde(skip)]
    pub hotbar_slot: u32,
    /// The skin the player asked for when it joined (`AuthRegisterRequest::skin`), which the
    /// others are given with it. Not saved: it is the client's choice, sent at each join.
    #[serde(skip)]
    pub skin: PlayerSkin,
    /// The mount the player rides (`riding`). Part of the `MovementState`; not saved: a player
    /// who joins stands.
    #[serde(skip)]
    pub riding: Option<Riding>,
    /// The chair the player sits on (`sitting`). Part of the `MovementState`; not saved.
    #[serde(skip)]
    pub sitting: Option<super::sitting::Seat>,
    /// The bed the player lies in (`sleeping`). Part of the `MovementState`; not saved: a player
    /// who joins is up.
    #[serde(skip)]
    pub sleeping: Option<super::sleeping::Rest>,
    /// Where the player stands aboard a vehicle, in its grid (`vehicles::aboard`): `position`
    /// and `velocity` stay in the world, found from it. Part of the `MovementState`; not saved.
    #[serde(skip)]
    pub deck: Option<crate::vehicles::aboard::Deck>,
    /// The status effects on the player (`effects`). Only the server changes them; saved.
    #[serde(default)]
    pub effects: StatusEffects,
    /// The wizardry of the player: its ether and the glyphs it learned (`spells`). Part of the
    /// `MovementState`; saved.
    #[serde(default)]
    pub spellbook: super::spells::Spellbook,
    /// The level of slowness of the player, from its effects (`Player::tick_effects`). Part of
    /// the `MovementState`, as it slows the player. Not saved: the effects give it again.
    #[serde(skip)]
    pub slowness: u8,
    /// The level of swiftness of the player, as `slowness`.
    #[serde(skip)]
    pub swiftness: u8,
    /// The level of jump boost of the player, as `slowness`: it jumps higher.
    #[serde(skip)]
    pub jump_boost: u8,
    /// How long the player has raised its shield, in ms (`shield::raise_shield`). Part of the
    /// `MovementState`. Not saved.
    #[serde(skip)]
    pub shield_ms: u32,
    /// The time left, in ms of input, before a shield knocked down may be raised again. Part
    /// of the `MovementState`. Not saved.
    #[serde(skip)]
    pub shield_disabled_ms: u32,
    /// How many hits the shield of the player parried, wrapping: the clients hear each one. Not
    /// saved.
    #[serde(skip)]
    pub parries: u8,
    /// The cadence, the guard, the posture and the stun of the player under crossing blades
    /// (`fencing`). Part of the `MovementState`: the others see the guard and the charge. Not
    /// saved.
    #[serde(skip)]
    pub fencing: super::fencing::Fencing,
    /// How many hits of players the player took in the chain under way, which scale the next
    /// (`fencing::chained_damage`): back to 0 once it is on the ground and out of hitstun. Only
    /// the server counts it. Not saved.
    #[serde(skip)]
    pub chain_hits: u8,
    /// The player whose blow last threw the player (`fencing::Fencing::thrown`), told as the
    /// striker of its wall splat. Only the server knows it. Not saved.
    #[serde(skip)]
    pub thrower: Option<PlayerId>,
    /// The way the keys of the last input of the player led across, a unit vector of the frame
    /// of its gravity, or zero: it bends the throws the player takes (`Player::throw`). Not
    /// saved.
    #[serde(skip)]
    pub steer: Vec2,
    /// The way and the speed the last input moved the player across, in blocks/s of the frame
    /// of its gravity: a blow struck toward its target gains its momentum (`fencing::momentum`).
    /// Not saved.
    #[serde(skip)]
    pub pace: Vec2,
    /// Whether a mover pushes the player in this input (`pushing::push_by_movers`), which
    /// brakes its walk (`pushing::MOVER_BRAKE`). Set again at each input. Not saved.
    #[serde(skip)]
    pub mover_pressed: bool,
    /// Whether the slide under way already swept a player off its feet (`fencing::Blow::Sweep`),
    /// once a slide. Only the server knows it. Not saved.
    #[serde(skip)]
    pub swept: bool,
    /// How many times each hand of the player was used by a right click, wrapping: the clients
    /// swing the hand used (`hands`). Not saved.
    #[serde(skip)]
    pub hand_uses: super::hands::HandUses,
    /// The points of health the blows of hostiles struck at the player while it rode a steed
    /// took from the steed instead, which the server takes from it (`companions`). Not saved.
    #[serde(skip)]
    pub mount_blows: u32,
    /// The boxes a mod of the server lets the player build in (`players.set-build-zones`), each
    /// `(min, max)` with both corners included: while there are some, a block it would break or
    /// place, or a liquid or a fire it would pour or light, outside all of them is refused, by
    /// the server and by the client's prediction alike (`Player::may_build_at`). Not saved: the
    /// server tells the client (`ServerToClientMessage::BuildZones`).
    #[serde(skip)]
    pub build_zones: Option<Vec<(IVec3, IVec3)>>,
    /// The items whose right clicks go to a mod of the server (`registry.on-use-item`), in place
    /// of what they do: they place, eat and use nothing. Not saved: the server sets them from
    /// its mods, the client from what the server tells it (`ModNames::used_items`).
    #[serde(skip)]
    pub scripted_items: Vec<ItemId>,
    /// How many times the player was teleported (`MovementState::teleported`) or went through a
    /// portal, wrapping. Part of the `MovementState`: a change of it is a jump the clients draw at
    /// once, and that no blow is judged across. Not saved.
    #[serde(skip)]
    pub teleport_epoch: u16,
    /// The square of the land its Earth is wrapped from, once it left it for the open space
    /// (`world::solar`, `Solar::anchor_of`): part of the `MovementState`, so that the client
    /// draws the sky turned as the server crosses it.
    #[serde(default)]
    pub sky_anchor: bevy::math::IVec2,
    /// Whether the blows of the other players do nothing to the player (a game's spawn shield):
    /// each one is told `Shielded` (`StruckKind`), with no damage, no push and no hitstun; nor
    /// do the blows of the mobs. Only the server sets it. Not saved.
    #[serde(skip)]
    pub damage_immune: bool,
    /// Persistent key-value data stored per pack/mod (`pack_id -> (key -> value)`),
    /// saved with the player in `players/<name>.ron`. Bounded by `MOD_DATA_KEYS`,
    /// `MOD_DATA_KEY_BYTES` and `MOD_DATA_VALUE_BYTES` (`Player::mod_data_set`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mod_data: BTreeMap<String, BTreeMap<String, String>>,
}

/// What the movement simulation carries over from one input to the next. The server sends it
/// with each acknowledgement, so that a client resumes its prediction from the very same state.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy, Default)]
pub struct MovementState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub is_flying: bool,
    pub is_sprinting: bool,
    pub is_sneaking: bool,
    pub is_swimming: bool,
    /// `Player::is_gliding`: the others see the wings open.
    pub is_gliding: bool,
    /// `Player::forbidden_moves`.
    pub forbidden_moves: ForbiddenMoves,
    /// `Player::in_storm`.
    pub in_storm: bool,
    pub fall_distance: f32,
    /// `Player::gravity`.
    pub gravity: Gravity,
    pub portal_rest: Option<PortalRest>,
    /// `Player::dragged_ms`.
    pub dragged_ms: u32,
    /// `Player::footwork`: the others see the roll, the slide, the mantle and the wall-kick.
    pub footwork: Footwork,
    /// `Player::bow_draw_ms`: the others see the bow drawn.
    pub bow_draw_ms: u32,
    /// `Player::pearl_wait_ms`.
    pub pearl_wait_ms: u32,
    /// `Player::pearl_cooldown_ms`.
    pub pearl_cooldown_ms: u32,
    /// `Player::combat`.
    pub combat: CombatStyle,
    /// `Player::riding`: the others see the player seated.
    pub riding: Option<Riding>,
    /// `Player::slowness`.
    pub slowness: u8,
    /// `Player::swiftness`.
    pub swiftness: u8,
    /// `Player::jump_boost`.
    pub jump_boost: u8,
    /// `Player::shield_ms`: the others see the shield raised.
    pub shield_ms: u32,
    /// `Player::shield_disabled_ms`.
    pub shield_disabled_ms: u32,
    /// `Player::fencing`: the others see the guard, the charge and the wind-up.
    pub fencing: super::fencing::Fencing,
    /// `Player::sitting`: the others see the player seated.
    pub sitting: Option<super::sitting::Seat>,
    /// `Player::sleeping`: the others see the player lying in its bed.
    pub sleeping: Option<super::sleeping::Rest>,
    /// `Player::deck`: aboard, the state that the reconciliation compares, rather than the world
    /// position and velocity, which follow the vehicle as each side draws it.
    pub deck: Option<crate::vehicles::aboard::Deck>,
    /// `Player::spellbook`: the others see the staff raised to trace.
    pub spellbook: super::spells::Spellbook,
    /// `Player::teleport_epoch`.
    pub teleport_epoch: u16,
    /// `Player::sky_anchor`.
    pub sky_anchor: bevy::math::IVec2,
}

/// How far apart a continuous value of two movement states may be for them to be the same
/// (`MovementState::approx_eq`): a millimetre, a millimetre a second, far below what a player
/// sees and far above the float noise of a replay.
pub const STATE_EPSILON: f32 = 1e-3;

impl MovementState {
    /// Whether `self` and `other` are the same state: their continuous values (the position, the
    /// velocity, the fall, the ether, the posture, the push of the jetpack, the length of the
    /// chain of a grapple) within
    /// `STATE_EPSILON` of each other, and every other field (the flags, the timers, the states of
    /// the moves, `teleport_epoch`) equal, but `sky_anchor`, which the server tells. The
    /// reconciliation compares the prediction with the server's state by it.
    pub fn approx_eq(&self, other: &Self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= STATE_EPSILON;
        // Aboard the same vehicle, the place on its deck is compared, not the world's, which
        // each side finds from the vehicle as it drew it
        let (mine, theirs) = match (self.deck, other.deck) {
            (Some(mine), Some(theirs)) if mine.vehicle == theirs.vehicle => (
                (mine.position, mine.velocity),
                (theirs.position, theirs.velocity),
            ),
            _ => (
                (self.position, self.velocity),
                (other.position, other.velocity),
            ),
        };
        let ropes_near = match (self.footwork.rope, other.footwork.rope) {
            (Some(mine), Some(theirs)) => near(mine.length, theirs.length),
            (mine, theirs) => mine.is_none() && theirs.is_none(),
        };
        let continuous_near = mine.0.abs_diff_eq(theirs.0, STATE_EPSILON)
            && mine.1.abs_diff_eq(theirs.1, STATE_EPSILON)
            && near(self.fall_distance, other.fall_distance)
            && near(self.spellbook.ether, other.spellbook.ether)
            && near(self.fencing.posture, other.fencing.posture)
            && self
                .footwork
                .jet_thrust
                .abs_diff_eq(other.footwork.jet_thrust, STATE_EPSILON)
            && ropes_near;
        if !continuous_near {
            return false;
        }
        // The rest is compared exactly: `other` with the continuous values of `self`
        let mut aligned = *other;
        aligned.position = self.position;
        aligned.velocity = self.velocity;
        if let (Some(mine), Some(theirs)) = (self.deck, aligned.deck.as_mut()) {
            if mine.vehicle == theirs.vehicle {
                theirs.position = mine.position;
                theirs.velocity = mine.velocity;
            }
        }
        aligned.sky_anchor = self.sky_anchor;
        aligned.fall_distance = self.fall_distance;
        aligned.spellbook.ether = self.spellbook.ether;
        aligned.fencing.posture = self.fencing.posture;
        aligned.footwork.jet_thrust = self.footwork.jet_thrust;
        if let (Some(mine), Some(theirs)) = (self.footwork.rope, aligned.footwork.rope.as_mut()) {
            theirs.length = mine.length;
        }
        *self == aligned
    }

    /// The state moved by a teleport to `position`, the middle of its box along `gravity` (`/tp`,
    /// a mod, the void, a respawn, a rift pearl): still, in the air, with no fall, off any mount,
    /// seat, bed or deck, its footwork, its glide, its drag and its rest on a portal forgotten. The rest
    /// stays: what the rules give the player (`forbidden_moves`, `combat`, `in_storm`,
    /// `pearl_cooldown_ms`), its wizardry (`spellbook`), its fencing and its waits, so that the
    /// client's prediction resumes from it as the server goes on. `teleport_epoch` goes up by one.
    pub fn teleported(self, position: Vec3, gravity: Gravity) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            on_ground: false,
            is_gliding: false,
            fall_distance: 0.0,
            gravity,
            portal_rest: None,
            dragged_ms: 0,
            footwork: Footwork::default(),
            riding: None,
            sitting: None,
            sleeping: None,
            deck: None,
            teleport_epoch: self.teleport_epoch.wrapping_add(1),
            ..self
        }
    }
}

/// The fastest a launch of a mod (`Player::launch`) leaves a player, in blocks/s.
pub const LAUNCH_SPEED: f32 = 50.0;

/// The upward velocity a knock back gives at least, in blocks/s: a hop of a quarter of a block.
pub const KNOCK_BACK_HOP: f32 = 4.0;

/// How long a throw of a rift pearl makes a player wait by default, in ms.
fn pearl_cooldown_ms() -> u32 {
    crate::world::pearl::PEARL_COOLDOWN_TICKS * 1000 / crate::TICKS_PER_SECOND as u32
}

fn full_health() -> u32 {
    MAX_HEALTH
}

/// The weight of a player in the world, until its first input weighs it.
fn full_weight() -> f32 {
    1.0
}

/// Size of a player's collision box, in blocks.
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_WIDTH: f32 = 0.8;

impl Player {
    /// Adds `wear` to the tool or weapon in `slot` by its use, as `Inventory::wear_tool`; in
    /// creative nothing wears, and nothing breaks. Returns whether it broke.
    pub fn wear_tool(&mut self, slot: u32, wear: u32) -> bool {
        !self.game_mode.is_creative() && self.inventory.wear_tool(slot, wear)
    }

    pub fn movement_state(&self) -> MovementState {
        MovementState {
            position: self.position,
            velocity: self.velocity,
            on_ground: self.on_ground,
            is_flying: self.is_flying,
            is_sprinting: self.is_sprinting,
            is_sneaking: self.is_sneaking,
            is_swimming: self.is_swimming,
            is_gliding: self.is_gliding,
            forbidden_moves: self.forbidden_moves,
            in_storm: self.in_storm,
            fall_distance: self.fall_distance,
            gravity: self.gravity,
            portal_rest: self.portal_rest,
            dragged_ms: self.dragged_ms,
            footwork: self.footwork,
            bow_draw_ms: self.bow_draw_ms,
            pearl_wait_ms: self.pearl_wait_ms,
            pearl_cooldown_ms: self.pearl_cooldown_ms,
            combat: self.combat,
            riding: self.riding,
            slowness: self.slowness,
            swiftness: self.swiftness,
            jump_boost: self.jump_boost,
            shield_ms: self.shield_ms,
            shield_disabled_ms: self.shield_disabled_ms,
            fencing: self.fencing,
            sitting: self.sitting,
            sleeping: self.sleeping,
            deck: self.deck,
            spellbook: self.spellbook,
            teleport_epoch: self.teleport_epoch,
            sky_anchor: self.sky_anchor,
        }
    }

    pub fn set_movement_state(&mut self, state: MovementState) {
        self.position = state.position;
        self.velocity = state.velocity;
        self.on_ground = state.on_ground;
        self.is_flying = state.is_flying;
        self.is_sprinting = state.is_sprinting;
        self.is_sneaking = state.is_sneaking;
        self.is_swimming = state.is_swimming;
        self.is_gliding = state.is_gliding;
        self.forbidden_moves = state.forbidden_moves;
        self.in_storm = state.in_storm;
        self.fall_distance = state.fall_distance;
        self.gravity = state.gravity;
        self.portal_rest = state.portal_rest;
        self.dragged_ms = state.dragged_ms;
        self.footwork = state.footwork;
        self.bow_draw_ms = state.bow_draw_ms;
        self.pearl_wait_ms = state.pearl_wait_ms;
        self.pearl_cooldown_ms = state.pearl_cooldown_ms;
        self.combat = state.combat;
        self.riding = state.riding;
        self.slowness = state.slowness;
        self.swiftness = state.swiftness;
        self.jump_boost = state.jump_boost;
        self.shield_ms = state.shield_ms;
        self.shield_disabled_ms = state.shield_disabled_ms;
        self.fencing = state.fencing;
        self.sitting = state.sitting;
        self.sleeping = state.sleeping;
        self.deck = state.deck;
        self.spellbook = state.spellbook;
        self.teleport_epoch = state.teleport_epoch;
        self.sky_anchor = state.sky_anchor;
    }

    /// Moves the player by a teleport (`MovementState::teleported`).
    pub fn teleport(&mut self, position: Vec3, gravity: Gravity) {
        self.set_movement_state(self.movement_state().teleported(position, gravity));
    }

    /// Whether the player drifts: it weighs less than `DRIFT_WEIGHT` and does not fly. It keeps
    /// its velocity, never stands, and pushes off what it touches (`movement`).
    pub fn drifts(&self) -> bool {
        !self.is_flying && self.weight < DRIFT_WEIGHT
    }

    /// The gravity the player feels, in blocks/s² along its gravity's pull (negative, as
    /// `GRAVITY`): the world's times its weight.
    pub fn felt_gravity(&self) -> f32 {
        GRAVITY * self.weight
    }

    /// The half size, in the world, of the collision box of the player: `width` across and
    /// `height` along its gravity.
    pub fn half_size(&self) -> Vec3 {
        self.gravity.half_size(self.width, self.height)
    }

    /// Turns the player to `gravity`, its centre moved to `position`, which the caller chose for
    /// its box along the new gravity to fit there. The velocity is kept as it is in the world,
    /// so a jump across goes on in the new frame; the player is in the air, and its fall starts
    /// over.
    pub fn set_gravity(&mut self, gravity: Gravity, position: Vec3) {
        self.gravity = gravity;
        self.position = position;
        self.on_ground = false;
        self.fall_distance = 0.0;
        // An edge walked off in the old frame is no ground to jump from in the new one, and a
        // ledge climbed in it is no ledge in the new one, nor a cable hung from along the old up,
        // nor a wall bitten into across it
        self.footwork.coyote_ms = 0;
        self.footwork.mantle = None;
        self.footwork.zip = None;
        self.footwork.cling = None;
    }

    /// What the portals know of the player going through them: its box, and the floor portal it
    /// rests on.
    pub fn passer(&self) -> Passer {
        Passer::new(
            Vec3::new(self.width, self.height, self.width) / 2.0,
            self.portal_rest,
        )
    }

    pub fn is_dead(&self) -> bool {
        self.health == 0
    }

    /// The one door of damage: takes `amount` points of health from `source`, if the game mode
    /// lets it and the player was not hit within the last `INVULNERABILITY_TICKS` (unless the
    /// source pierces that), and names the cause when none is left. A hit by a mob is
    /// remembered for `THROWN_OFF_TICKS` even when it is ignored, as its knock back is not.
    /// The armour worn absorbs its share first and wears (`Player::absorb`). Returns whether the
    /// hit landed, even when the armour left nothing of it.
    pub fn hurt(&mut self, amount: u32, source: DamageSource) -> bool {
        if amount == 0 || self.is_dead() || !self.game_mode.takes_damage() {
            return false;
        }
        if matches!(source, DamageSource::Fire | DamageSource::Lava) && self.resists_fire() {
            return false;
        }
        if let DamageSource::Mob(kind) | DamageSource::Giant(kind, _) = source {
            self.last_mob_hit = Some((kind, THROWN_OFF_TICKS));
        }
        if self.invulnerable_ticks > 0 && !source.pierces_invulnerability() {
            return false;
        }
        self.invulnerable_ticks = INVULNERABILITY_TICKS;
        let amount = self.absorb(amount, source);
        self.health = self.health.saturating_sub(amount);
        self.exhaust(DAMAGE_EXHAUSTION);
        if self.is_dead() {
            self.progress.stats.deaths += 1;
            self.waypoints.last_death = Some(self.position.floor().as_ivec3());
            let thrown_by = self.last_mob_hit.map(|(kind, _)| kind);
            self.death_cause = Some(DeathCause::of(source, thrown_by));
            self.slain_at = Some(self.position);
        }
        true
    }

    /// Counts down the invulnerability and the memory of the last mob hit, once a tick.
    pub fn tick_damage_timers(&mut self) {
        self.invulnerable_ticks = self.invulnerable_ticks.saturating_sub(1);
        self.last_mob_hit = self
            .last_mob_hit
            .map(|(kind, ticks)| (kind, ticks - 1))
            .filter(|&(_, ticks)| ticks > 0);
    }

    /// Pushes the player away along the horizontal part of `direction` at `strength` blocks/s,
    /// half that while it sneaks, and lifts it in a small hop. The movement simulation carries the
    /// push on through the air, as it does a portal's, brakes it on the ground (at once up to the
    /// walking speed: `movement::brake_on_the_ground`) and drops it in a liquid or in flight; as
    /// the velocity is part of the `MovementState`, the client resumes from the push.
    /// Horizontal and up are those of the player's gravity: on a wall, it is pushed along the
    /// wall and hops off it.
    pub fn knock_back(&mut self, direction: Vec3, strength: f32) {
        if self.is_dead() {
            return;
        }
        let strength = if self.is_sneaking {
            strength / 2.0
        } else {
            strength
        };
        let frame = self.gravity;
        let push = frame.to_local(direction).with_y(0.0).normalize_or_zero() * strength;
        let mut velocity = frame.to_local(self.velocity);
        velocity.x = push.x;
        velocity.z = push.z;
        if !self.is_flying {
            velocity.y = velocity.y.max(KNOCK_BACK_HOP);
        }
        self.velocity = frame.to_world(velocity);
    }

    /// The push of a blow under crossing blades (`fencing`): `strength` blocks/s along the
    /// horizontal part of `direction`, bent by the way the player holds (`steer`,
    /// `fencing::influenced`), added to the velocity the player has rather than put in place of
    /// it, up to `fencing::MOST_THROW_SPEED` across, and the small hop of a knock back. The
    /// movement brakes it as it does a knock back's; sneaking does not lessen it. Horizontal and
    /// up are those of the player's gravity, as for `knock_back`.
    pub fn throw(&mut self, direction: Vec3, strength: f32) {
        if self.is_dead() {
            return;
        }
        let frame = self.gravity;
        let away = frame.to_local(direction).xz().normalize_or_zero();
        let push = if away == Vec2::ZERO {
            Vec2::ZERO
        } else {
            super::fencing::influenced(away, self.steer) * strength
        };
        let mut velocity = frame.to_local(self.velocity);
        let before = velocity.xz();
        let most = super::fencing::MOST_THROW_SPEED.max(before.length());
        let across = (before + push).clamp_length_max(most);
        velocity.x = across.x;
        velocity.z = across.y;
        if !self.is_flying {
            velocity.y = velocity.y.max(KNOCK_BACK_HOP);
        }
        self.velocity = frame.to_world(velocity);
    }

    /// Adds `velocity`, in blocks/s, to the velocity of the player, a launch of a mod
    /// (`players.launch`): its length ends at `LAUNCH_SPEED` at most. As a knock back's, the
    /// movement simulation carries the horizontal part through the air and brakes it on the
    /// ground; a player in flight is not launched. Nothing for a velocity that is not finite, or
    /// for a dead player. A launch away from the ground of the player's gravity lifts it off.
    pub fn launch(&mut self, velocity: Vec3) {
        if self.is_dead() || self.is_flying || !velocity.is_finite() {
            return;
        }
        self.velocity = (self.velocity + velocity).clamp_length_max(LAUNCH_SPEED);
        if self.gravity.to_local(self.velocity).y > 0.0 {
            self.on_ground = false;
        }
    }

    /// Whether the player may change the block at `pos`: always, unless a mod gave it build
    /// zones (`build_zones`), which must hold it then.
    pub fn may_build_at(&self, pos: IVec3) -> bool {
        self.build_zones.as_ref().is_none_or(|zones| {
            zones
                .iter()
                .any(|(min, max)| pos.cmpge(*min).all() && pos.cmple(*max).all())
        })
    }

    /// A Drowner grabs the player: in a liquid it is dragged down at `DRAG_SPEED` and cannot
    /// swim up for `DRAG_MS` of its inputs, which the movement simulation counts down.
    pub fn drag(&mut self) {
        if !self.is_dead() {
            self.dragged_ms = DRAG_MS;
        }
    }

    /// Brings a dead player back to life at `spawn`, standing still, in full health and fed:
    /// teleported there upright (`MovementState::teleported`), out of every move, its bow, its
    /// shield, its fencing and its staff at rest and its ether full. What the rules give it and
    /// the glyphs it learned stay.
    pub fn respawn(&mut self, spawn: Vec3) {
        let state = self.movement_state().teleported(spawn, Gravity::Down);
        self.set_movement_state(MovementState {
            on_ground: true,
            is_flying: self.is_flying && self.game_mode.can_fly(),
            is_sprinting: false,
            is_sneaking: false,
            is_swimming: false,
            bow_draw_ms: 0,
            pearl_wait_ms: 0,
            slowness: 0,
            swiftness: 0,
            jump_boost: 0,
            shield_ms: 0,
            shield_disabled_ms: 0,
            fencing: Default::default(),
            spellbook: super::spells::Spellbook {
                known: state.spellbook.known,
                ..Default::default()
            },
            ..state
        });
        self.health = MAX_HEALTH;
        self.armour_carry = 0;
        self.death_cause = None;
        self.invulnerable_ticks = 0;
        self.last_mob_hit = None;
        self.air = MAX_AIR;
        self.drowning_ticks = 0;
        // a full bottle, so that one who comes back where nothing is breathed has time
        self.bottle = MAX_BOTTLE;
        self.burning_ticks = 0;
        self.fire_damage_wait = 0;
        self.lava_damage_wait = 0;
        self.food = MAX_FOOD;
        self.saturation = RESPAWN_SATURATION;
        self.exhaustion = 0.0;
        self.effects.clear();
    }

    pub fn new(id: PlayerId, name: String, position: Vec3, camera_transform: Transform) -> Self {
        Self {
            id,
            name,
            position,
            camera_transform,
            velocity: Vec3::ZERO,
            on_ground: true,
            is_flying: false,
            is_sprinting: false,
            is_sneaking: false,
            is_swimming: false,
            is_gliding: false,
            forbidden_moves: ForbiddenMoves::default(),
            in_storm: false,
            cable_from: None,
            fall_distance: 0.0,
            gravity: Gravity::Down,
            weight: full_weight(),
            game_mode: GameMode::default(),
            mode_before_spectator: None,
            health: MAX_HEALTH,
            armour_carry: 0,
            death_cause: None,
            food: MAX_FOOD,
            saturation: RESPAWN_SATURATION,
            exhaustion: 0.0,
            experience: Experience::default(),
            progress: Progress::default(),
            waypoints: Waypoints::default(),
            village: Default::default(),
            inventory: Inventory::new(),
            height: PLAYER_HEIGHT,
            width: PLAYER_WIDTH,
            last_input_processed: 0,
            last_input_seq: 0,
            last_input_tick: 0,
            mining_carry_ms: 0,
            mining_at: None,
            mining_carry_steps: 0,
            mining_wait_ms: 0,
            place_wait_ms: 0,
            eat_ms: 0,
            eat_slot: 0,
            portal_triggers_held: [false; 2],
            portal_rest: None,
            invulnerable_ticks: 0,
            last_mob_hit: None,
            slain_at: None,
            air: MAX_AIR,
            drowning_ticks: 0,
            bottle: MAX_BOTTLE,
            burning_ticks: 0,
            fire_damage_wait: 0,
            lava_damage_wait: 0,
            dragged_ms: 0,
            footwork: Footwork::default(),
            bow_draw_ms: 0,
            pearl_wait_ms: 0,
            pearl_cooldown_ms: pearl_cooldown_ms(),
            combat: CombatStyle::default(),
            is_swinging: false,
            hotbar_slot: 0,
            skin: PlayerSkin::default(),
            riding: None,
            sitting: None,
            sleeping: None,
            deck: None,
            effects: StatusEffects::default(),
            spellbook: Default::default(),
            slowness: 0,
            swiftness: 0,
            jump_boost: 0,
            shield_ms: 0,
            shield_disabled_ms: 0,
            parries: 0,
            fencing: Default::default(),
            chain_hits: 0,
            thrower: None,
            steer: Vec2::ZERO,
            pace: Vec2::ZERO,
            mover_pressed: false,
            swept: false,
            hand_uses: Default::default(),
            mount_blows: 0,
            build_zones: None,
            scripted_items: Vec::new(),
            teleport_epoch: 0,
            sky_anchor: Default::default(),
            damage_immune: false,
            mod_data: BTreeMap::new(),
        }
    }

    /// The value a pack's mod stored under `key` for this player.
    pub fn mod_data_get(&self, pack: &str, key: &str) -> Option<&str> {
        self.mod_data.get(pack)?.get(key).map(String::as_str)
    }

    /// Stores `value` under `key` for the pack `pack`, refused when the key is empty or longer
    /// than `MOD_DATA_KEY_BYTES`, the value longer than `MOD_DATA_VALUE_BYTES`, or when the pack
    /// already holds `MOD_DATA_KEYS` other keys.
    pub fn mod_data_set(&mut self, pack: &str, key: &str, value: &str) -> Result<(), String> {
        if key.is_empty() {
            return Err("the key is empty".to_string());
        }
        if key.len() > MOD_DATA_KEY_BYTES {
            return Err(format!(
                "the key is {} bytes, over {MOD_DATA_KEY_BYTES}",
                key.len()
            ));
        }
        if value.len() > MOD_DATA_VALUE_BYTES {
            return Err(format!(
                "the value is {} bytes, over {MOD_DATA_VALUE_BYTES}",
                value.len()
            ));
        }
        let entries = self.mod_data.entry(pack.to_string()).or_default();
        if !entries.contains_key(key) && entries.len() >= MOD_DATA_KEYS {
            if entries.is_empty() {
                self.mod_data.remove(pack);
            }
            return Err(format!("the pack already stores {MOD_DATA_KEYS} keys"));
        }
        entries.insert(key.to_string(), value.to_string());
        Ok(())
    }

    /// Removes what the pack `pack` stored under `key`: whether there was something.
    pub fn mod_data_remove(&mut self, pack: &str, key: &str) -> bool {
        let Some(entries) = self.mod_data.get_mut(pack) else {
            return false;
        };
        let removed = entries.remove(key).is_some();
        if entries.is_empty() {
            self.mod_data.remove(pack);
        }
        removed
    }

    /// The keys the pack `pack` stored for this player, in order.
    pub fn mod_data_keys(&self, pack: &str) -> Vec<&str> {
        self.mod_data
            .get(pack)
            .map(|entries| entries.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }
}

/// The most keys a pack stores per player (`Player::mod_data_set`).
pub const MOD_DATA_KEYS: usize = 64;
/// The longest key of a pack's data on a player, in bytes.
pub const MOD_DATA_KEY_BYTES: usize = 256;
/// The longest value of a pack's data on a player, in bytes.
pub const MOD_DATA_VALUE_BYTES: usize = 4096;

impl Default for Player {
    fn default() -> Self {
        Self::new(0, "Default".into(), Vec3::ZERO, Transform::default())
    }
}

/// Where the player's camera is: at its eyes, or in third person behind it or in front of it,
/// looking back at it. Whatever the view, the player aims and walks the way it looks: the camera
/// of the inputs is its look (`ViewMode::look`), not the camera drawn in front of it.
#[derive(Debug, PartialEq, Clone, Copy, Resource, Serialize, Deserialize, Default)]
pub enum ViewMode {
    #[default]
    FirstPerson,
    /// Third person, from behind.
    ThirdPerson,
    /// Third person, from the front, the camera facing the player.
    ThirdPersonFront,
}

impl ViewMode {
    /// The next view of the view mode key, as in Minecraft: behind the player, in front of it,
    /// then back at its eyes.
    pub fn next(self) -> Self {
        match self {
            ViewMode::FirstPerson => ViewMode::ThirdPerson,
            ViewMode::ThirdPerson => ViewMode::ThirdPersonFront,
            ViewMode::ThirdPersonFront => ViewMode::FirstPerson,
        }
    }

    pub fn toggle(&mut self) {
        *self = self.next();
    }

    pub fn is_first_person(self) -> bool {
        self == ViewMode::FirstPerson
    }

    /// The way the player looks, from the direction its camera looks: the camera in front of
    /// the player looks back at it.
    pub fn look_direction(self, camera_forward: Vec3) -> Vec3 {
        match self {
            ViewMode::ThirdPersonFront => -camera_forward,
            _ => camera_forward,
        }
    }

    /// The look of the player, from its camera: the camera itself, but turned around its up
    /// axis in front of the player, which keeps the up of the view and reverses where it looks.
    pub fn look(self, camera: &Transform) -> Transform {
        match self {
            ViewMode::ThirdPersonFront => Transform {
                rotation: camera.rotation * Quat::from_rotation_y(std::f32::consts::PI),
                ..*camera
            },
            _ => *camera,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::game_mode::{INVULNERABILITY_TICKS, THROWN_OFF_TICKS};
    use crate::world::MobKind;

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    #[test]
    fn the_view_mode_key_goes_behind_then_in_front_then_back_to_the_eyes() {
        let mut view = ViewMode::FirstPerson;
        let mut seen = vec![];
        for _ in 0..4 {
            view.toggle();
            seen.push(view);
        }
        assert_eq!(
            seen,
            [
                ViewMode::ThirdPerson,
                ViewMode::ThirdPersonFront,
                ViewMode::FirstPerson,
                ViewMode::ThirdPerson
            ]
        );
    }

    #[test]
    fn in_front_of_the_player_its_look_is_the_camera_turned_around() {
        // A camera in front of the player, looking down at it from above
        let camera = Transform::from_xyz(0.0, 2.0, -4.0).looking_at(Vec3::ZERO, Vec3::Y);
        let look = ViewMode::ThirdPersonFront.look(&camera);
        assert!(look.forward().distance(-*camera.forward()) < 1e-5);
        assert!(look.up().distance(*camera.up()) < 1e-5);
        assert_eq!(look.translation, camera.translation);
        assert_eq!(
            ViewMode::ThirdPersonFront.look_direction(*camera.forward()),
            -*camera.forward()
        );
        for view in [ViewMode::FirstPerson, ViewMode::ThirdPerson] {
            assert_eq!(view.look(&camera), camera);
        }
    }

    #[test]
    fn the_hand_holds_the_item_of_the_selected_hotbar_slot_and_nothing_beyond_the_hotbar() {
        let mut inventory = Inventory::new();
        inventory.inner.insert(0, stack(ItemId::Dirt, 1));
        inventory.inner.insert(8, stack(ItemId::Stick, 1));
        inventory
            .inner
            .insert(HOTBAR_SLOTS, stack(ItemId::Cobblestone, 1));
        let item_in_hand = |slot| inventory.in_hand(slot).map(|held| held.item);
        assert_eq!(item_in_hand(0), Some(ItemId::Dirt));
        assert_eq!(item_in_hand(8), Some(ItemId::Stick));
        assert_eq!(inventory.in_hand(1), None, "an empty slot");
        assert_eq!(
            inventory.in_hand(HOTBAR_SLOTS),
            None,
            "a slot of the backpack"
        );
        assert_eq!(inventory.in_hand(u32::MAX), None);
    }

    #[test]
    fn the_hand_tells_whether_its_item_is_enchanted() {
        use crate::world::Enchantment;
        let mut inventory = Inventory::new();
        let sword = stack(ItemId::WoodenSword, 1);
        inventory.inner.insert(0, sword);
        inventory
            .inner
            .insert(1, sword.enchanted(Enchantment::Sharpness).unwrap());
        assert_eq!(inventory.in_hand(0).map(|held| held.enchanted), Some(false));
        assert_eq!(inventory.in_hand(1).map(|held| held.enchanted), Some(true));
    }

    fn max_stack() -> u32 {
        ItemId::Dirt.get_max_stack()
    }

    fn survivor() -> Player {
        Player::new(1, "survivor".into(), Vec3::ZERO, Transform::default())
    }

    #[test]
    fn a_hit_takes_its_points_of_health() {
        let mut player = survivor();
        assert!(player.hurt(3, DamageSource::Fire));
        assert_eq!(player.health, MAX_HEALTH - 3);
        assert_eq!(player.death_cause, None);
    }

    #[test]
    fn creative_dead_players_and_harmless_hits_take_nothing() {
        let mut creative = Player {
            game_mode: GameMode::Creative,
            ..survivor()
        };
        assert!(!creative.hurt(5, DamageSource::Lava));
        assert!(!creative.hurt(5, DamageSource::Void));
        assert_eq!(creative.health, MAX_HEALTH);

        let mut player = survivor();
        assert!(!player.hurt(0, DamageSource::Fall));
        assert_eq!(
            player.invulnerable_ticks, 0,
            "a harmless hit protects nothing"
        );

        player.health = 0;
        assert!(!player.hurt(2, DamageSource::Void));
        assert_eq!(player.death_cause, None);
    }

    #[test]
    fn a_second_hit_within_ten_ticks_is_ignored() {
        let mut player = survivor();
        assert!(player.hurt(2, DamageSource::Mob(MobKind::Wolf)));
        for _ in 1..INVULNERABILITY_TICKS {
            player.tick_damage_timers();
            assert!(!player.hurt(2, DamageSource::Fire));
        }
        assert_eq!(player.health, MAX_HEALTH - 2);
        player.tick_damage_timers();
        assert!(player.hurt(2, DamageSource::Fire));
        assert_eq!(player.health, MAX_HEALTH - 4);
    }

    #[test]
    fn the_void_and_starvation_pierce_the_invulnerability() {
        let mut player = survivor();
        player.hurt(1, DamageSource::Fall);
        assert!(player.hurt(1, DamageSource::Starvation));
        assert!(player.hurt(player.health, DamageSource::Void));
        assert_eq!(player.death_cause, Some(DeathCause::Void));
    }

    #[test]
    fn the_last_hit_names_the_cause_of_death() {
        let mut player = survivor();
        player.hurt(MAX_HEALTH - 1, DamageSource::Fire);
        assert_eq!(player.death_cause, None);
        for _ in 0..INVULNERABILITY_TICKS {
            player.tick_damage_timers();
        }
        player.hurt(5, DamageSource::Drowning);
        assert!(player.is_dead());
        assert_eq!(player.death_cause, Some(DeathCause::Drowning));
    }

    #[test]
    fn a_deadly_fall_within_three_seconds_of_a_mob_hit_is_the_mobs() {
        let fall_after = |ticks: u32| {
            let mut player = survivor();
            player.hurt(1, DamageSource::Mob(MobKind::Goat));
            for _ in 0..ticks {
                player.tick_damage_timers();
            }
            player.hurt(MAX_HEALTH, DamageSource::Fall);
            player.death_cause
        };
        assert_eq!(fall_after(20), Some(DeathCause::ThrownOff(MobKind::Goat)));
        assert_eq!(
            fall_after(THROWN_OFF_TICKS - 1),
            Some(DeathCause::ThrownOff(MobKind::Goat))
        );
        assert_eq!(fall_after(THROWN_OFF_TICKS), Some(DeathCause::Fall));
    }

    #[test]
    fn a_giants_blow_names_the_giant_and_its_blow_and_the_fall_it_throws_into() {
        use crate::world::giants::GiantBlow;
        let blow = DamageSource::Giant(MobKind::Behemoth, GiantBlow::Charge);
        let mut player = survivor();
        player.hurt(MAX_HEALTH * 4, blow);
        assert_eq!(
            player.death_cause,
            Some(DeathCause::Giant(MobKind::Behemoth, GiantBlow::Charge))
        );
        let mut player = survivor();
        player.hurt(1, blow);
        for _ in 0..INVULNERABILITY_TICKS {
            player.tick_damage_timers();
        }
        player.hurt(MAX_HEALTH, DamageSource::Fall);
        assert_eq!(
            player.death_cause,
            Some(DeathCause::ThrownOff(MobKind::Behemoth))
        );
    }

    #[test]
    fn a_mob_hit_swallowed_by_the_invulnerability_still_names_the_mob() {
        let mut player = survivor();
        player.hurt(1, DamageSource::Fire);
        assert!(!player.hurt(1, DamageSource::Mob(MobKind::Wolf)));
        for _ in 0..INVULNERABILITY_TICKS {
            player.tick_damage_timers();
        }
        player.hurt(MAX_HEALTH, DamageSource::Fall);
        assert_eq!(
            player.death_cause,
            Some(DeathCause::ThrownOff(MobKind::Wolf))
        );
    }

    /// A player under the rules of a game, who learned a glyph, in the middle of its moves.
    fn player_in_a_game() -> Player {
        use crate::players::spells::Glyph;
        use crate::world::CombatStyle;
        let mut player = survivor();
        player.forbidden_moves.sliding = true;
        player.combat = CombatStyle::Classic;
        player.in_storm = true;
        player.pearl_cooldown_ms = 9_000;
        player.spellbook.known.insert(Glyph::Blink);
        player.spellbook.ether = 3.0;
        player.velocity = Vec3::new(4.0, -12.0, 0.0);
        player.fall_distance = 20.0;
        player.footwork.coyote_ms = 80;
        player
    }

    #[test]
    fn a_teleport_keeps_the_rules_and_the_wizardry_and_counts_the_jump() {
        let mut player = player_in_a_game();
        let before = player.movement_state();
        player.teleport(Vec3::new(10.0, 70.0, 10.0), Gravity::Down);
        let after = player.movement_state();
        assert_eq!(after.position, Vec3::new(10.0, 70.0, 10.0));
        assert_eq!(after.velocity, Vec3::ZERO);
        assert_eq!(after.fall_distance, 0.0);
        assert_eq!(after.footwork, Footwork::default());
        assert!(!after.on_ground);
        assert_eq!(after.teleport_epoch, before.teleport_epoch + 1);
        // What the rules and the wizardry give it stays, as the server's next input has it
        assert_eq!(after.forbidden_moves, before.forbidden_moves);
        assert_eq!(after.combat, before.combat);
        assert!(after.in_storm);
        assert_eq!(after.pearl_cooldown_ms, 9_000);
        assert_eq!(after.spellbook, before.spellbook);
        // The count wraps
        player.teleport_epoch = u16::MAX;
        player.teleport(Vec3::ZERO, Gravity::Down);
        assert_eq!(player.teleport_epoch, 0);
    }

    #[test]
    fn a_respawn_keeps_the_rules_and_the_glyphs_learned_and_counts_the_jump() {
        use crate::players::spells::{Glyph, MAX_ETHER};
        let mut player = player_in_a_game();
        let before = player.movement_state();
        player.hurt(MAX_HEALTH, DamageSource::Void);
        player.respawn(Vec3::ONE);
        let after = player.movement_state();
        assert_eq!(after.position, Vec3::ONE);
        assert!(after.on_ground);
        assert_eq!(after.velocity, Vec3::ZERO);
        assert_eq!(after.teleport_epoch, before.teleport_epoch + 1);
        assert_eq!(after.forbidden_moves, before.forbidden_moves);
        assert_eq!(after.combat, before.combat);
        assert!(after.in_storm);
        assert_eq!(after.pearl_cooldown_ms, 9_000);
        assert!(after.spellbook.known.contains(Glyph::Blink));
        // the ether full again
        assert_eq!(after.spellbook.ether, MAX_ETHER);
    }

    #[test]
    fn states_within_a_millimetre_are_the_same_and_any_discrete_difference_is_not() {
        let state = player_in_a_game().movement_state();
        let mut close = state;
        close.position += Vec3::splat(9e-4);
        close.velocity -= Vec3::X * 9e-4;
        close.fall_distance += 9e-4;
        close.spellbook.ether -= 9e-4;
        // the push of the jetpack follows the velocity it brakes: as near as it
        close.footwork.jet_thrust += Vec3::Y * 9e-4;
        assert!(state.approx_eq(&close) && close.approx_eq(&state));
        assert_ne!(state, close, "not equal bit for bit");

        let mut far = state;
        far.position.y += 2e-3;
        assert!(!state.approx_eq(&far));
        let mut far = state;
        far.velocity.z += 2e-3;
        assert!(!state.approx_eq(&far));
        let mut far = state;
        far.footwork.jet_thrust.x += 2e-3;
        assert!(!state.approx_eq(&far));
        // A flag, a timer or a teleport is never near another
        let mut other = close;
        other.on_ground = !other.on_ground;
        assert!(!state.approx_eq(&other));
        let mut other = close;
        other.footwork.coyote_ms += 1;
        assert!(!state.approx_eq(&other));
        let mut other = close;
        other.teleport_epoch += 1;
        assert!(!state.approx_eq(&other));
        let mut nan = state;
        nan.position.x = f32::NAN;
        assert!(!nan.approx_eq(&nan));
    }

    #[test]
    fn a_respawn_forgets_the_timers() {
        let mut player = survivor();
        player.hurt(1, DamageSource::Mob(MobKind::Wolf));
        player.hurt(MAX_HEALTH, DamageSource::Void);
        player.respawn(Vec3::ONE);
        assert_eq!(player.invulnerable_ticks, 0);
        assert_eq!(player.last_mob_hit, None);
        assert!(player.hurt(1, DamageSource::Fall));
        player.health = 1;
        player.invulnerable_ticks = 0;
        player.hurt(1, DamageSource::Fall);
        assert_eq!(player.death_cause, Some(DeathCause::Fall));
    }

    #[test]
    fn a_knock_back_pushes_along_the_ground_with_a_hop() {
        let mut player = survivor();
        player.knock_back(Vec3::new(3.0, 5.0, 4.0), 10.0);
        assert!((player.velocity.x - 6.0).abs() < 1e-5);
        assert!((player.velocity.z - 8.0).abs() < 1e-5);
        assert_eq!(player.velocity.y, KNOCK_BACK_HOP);

        // A dead player stays where it lies
        let mut dead = Player {
            health: 0,
            ..survivor()
        };
        dead.knock_back(Vec3::X, 10.0);
        assert_eq!(dead.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_knock_back_on_a_wall_pushes_along_it_and_hops_off_it() {
        // Standing on the wall at +x: its up is -x
        let mut player = Player {
            gravity: Gravity::East,
            ..survivor()
        };
        player.knock_back(Vec3::new(5.0, 3.0, 4.0), 10.0);
        assert!(
            (player.velocity.y - 6.0).abs() < 1e-5,
            "{}",
            player.velocity
        );
        assert!(
            (player.velocity.z - 8.0).abs() < 1e-5,
            "{}",
            player.velocity
        );
        assert_eq!(player.velocity.x, -KNOCK_BACK_HOP);

        // A launch off the wall lifts it off; one into it does not
        player.on_ground = true;
        player.velocity = Vec3::ZERO;
        player.launch(Vec3::new(2.0, 1.0, 0.0));
        assert!(player.on_ground);
        player.launch(Vec3::new(-4.0, 0.0, 0.0));
        assert!(!player.on_ground);
    }

    #[test]
    fn add_to_empty_inventory_uses_first_slot() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 5));
        assert_eq!(inventory.inner.len(), 1);
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, 5));
    }

    #[test]
    fn add_stacks_onto_existing_partial_stack() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 5));
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 7));
        assert_eq!(inventory.inner.len(), 1);
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, 12));
    }

    #[test]
    fn add_different_item_goes_to_next_slot() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 5));
        inventory.add_item_to_inventory(stack(ItemId::Sand, 2));
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, 5));
        assert_eq!(inventory.inner[&1], stack(ItemId::Sand, 2));
    }

    #[test]
    fn add_overflowing_stack_spills_into_next_slot() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, max_stack() - 4));
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(inventory.inner.len(), 2);
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, max_stack()));
        assert_eq!(inventory.inner[&1], stack(ItemId::Dirt, 6));
    }

    #[test]
    fn add_more_than_a_stack_to_empty_inventory_spills_into_next_slot() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, max_stack() + 36));
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, max_stack()));
        assert_eq!(inventory.inner[&1], stack(ItemId::Dirt, 36));
    }

    #[test]
    fn add_returns_what_did_not_fit() {
        let mut inventory = Inventory::new();
        for slot in 1..MAX_INVENTORY_SLOTS {
            inventory.inner.insert(slot, stack(ItemId::Sand, 1));
        }
        assert_eq!(inventory.add_item_to_inventory(stack(ItemId::Dirt, 3)), 0);
        let lost = inventory.add_item_to_inventory(stack(ItemId::Dirt, max_stack()));
        assert_eq!(lost, 3);
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, max_stack()));
    }

    #[test]
    fn adding_nothing_takes_no_slot() {
        let mut inventory = Inventory::new();
        assert_eq!(inventory.add_item_to_inventory(stack(ItemId::Dirt, 0)), 0);
        assert!(inventory.inner.is_empty());
    }

    #[test]
    fn add_tops_up_a_later_partial_stack_before_an_earlier_empty_slot() {
        let mut inventory = Inventory::new();
        inventory
            .inner
            .insert(3, stack(ItemId::Dirt, max_stack() - 4));
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(inventory.inner[&3], stack(ItemId::Dirt, max_stack()));
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, 6));
        assert_eq!(inventory.inner.len(), 2);
    }

    #[test]
    fn add_skips_full_stack_of_same_item() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, max_stack()));
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 1));
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, max_stack()));
        assert_eq!(inventory.inner[&1], stack(ItemId::Dirt, 1));
    }

    #[test]
    fn filling_every_slot_then_adding_more_changes_nothing() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, max_stack() * MAX_INVENTORY_SLOTS));
        assert_eq!(inventory.inner.len(), MAX_INVENTORY_SLOTS as usize);
        for slot in 0..MAX_INVENTORY_SLOTS {
            assert_eq!(inventory.inner[&slot], stack(ItemId::Dirt, max_stack()));
        }

        let full = inventory.clone();
        let lost = inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(lost, 10);
        inventory.add_item_to_inventory(stack(ItemId::Sand, 10));
        assert_eq!(inventory, full);
    }

    #[test]
    fn add_item_to_stack_caps_at_max_stack() {
        let mut inventory = Inventory::new();
        assert_eq!(
            inventory.add_item_to_stack(3, 60, ItemId::Dirt, ItemId::Dirt.get_default_type()),
            60
        );
        assert_eq!(
            inventory.add_item_to_stack(3, 10, ItemId::Dirt, ItemId::Dirt.get_default_type()),
            4
        );
        assert_eq!(inventory.inner[&3], stack(ItemId::Dirt, max_stack()));
    }

    #[test]
    fn remove_partial_leaves_remainder() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(inventory.remove_item_from_stack(0, 4), 4);
        assert_eq!(inventory.inner[&0], stack(ItemId::Dirt, 6));
    }

    #[test]
    fn remove_total_empties_the_slot() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(inventory.remove_item_from_stack(0, 10), 10);
        assert!(!inventory.inner.contains_key(&0));
    }

    #[test]
    fn remove_more_than_present_returns_only_what_was_there() {
        let mut inventory = Inventory::new();
        inventory.add_item_to_inventory(stack(ItemId::Dirt, 10));
        assert_eq!(inventory.remove_item_from_stack(0, 25), 10);
        assert!(!inventory.inner.contains_key(&0));
    }

    #[test]
    fn remove_from_empty_slot_returns_zero() {
        let mut inventory = Inventory::new();
        assert_eq!(inventory.remove_item_from_stack(5, 3), 0);
        assert!(inventory.inner.is_empty());
    }

    #[test]
    fn a_tool_wears_down_then_breaks_at_its_durability() {
        let durability = ItemId::WoodenAxe.tool().unwrap().durability;
        let mut inventory = Inventory::new();
        inventory.inner.insert(2, stack(ItemId::WoodenAxe, 1));
        for wear in 1..durability {
            assert!(!inventory.wear_tool(2, 1));
            assert_eq!(inventory.inner[&2].item_type, ItemType::Tool { wear });
        }
        assert!(inventory.wear_tool(2, 1));
        assert!(inventory.inner.is_empty());
    }

    #[test]
    fn in_creative_a_tool_never_wears_nor_breaks() {
        let durability = ItemId::WoodenSword.tool().unwrap().durability;
        let mut player = Player {
            game_mode: GameMode::Creative,
            ..Default::default()
        };
        player
            .inventory
            .inner
            .insert(0, stack(ItemId::WoodenSword, 1));
        assert!(!player.wear_tool(0, durability));
        assert_eq!(
            player.inventory.inner[&0].item_type,
            ItemType::Tool { wear: 0 }
        );
        player.game_mode = GameMode::Survival;
        assert!(player.wear_tool(0, durability));
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn wearing_anything_but_a_tool_changes_nothing() {
        let mut inventory = Inventory::new();
        inventory.inner.insert(0, stack(ItemId::Dirt, 3));
        let before = inventory.clone();
        assert!(!inventory.wear_tool(0, 1));
        assert!(!inventory.wear_tool(1, 1));
        assert_eq!(inventory, before);
    }

    #[test]
    fn a_worn_tool_keeps_its_wear_when_moved_around() {
        let worn = ItemStack {
            item_type: ItemType::Tool { wear: 30 },
            ..stack(ItemId::WoodenPickaxe, 1)
        };
        let mut inventory = Inventory::new();
        assert_eq!(inventory.add_item_to_inventory(worn), 0);
        assert_eq!(inventory.inner[&0], worn);
        // A second tool never stacks onto the first one
        assert_eq!(
            inventory.add_item_to_inventory(stack(ItemId::WoodenPickaxe, 1)),
            0
        );
        assert_eq!(inventory.inner[&0], worn);
        assert_eq!(inventory.inner[&1], stack(ItemId::WoodenPickaxe, 1));
    }

    #[test]
    fn mod_data_is_set_read_and_removed_per_pack() {
        let mut player = Player::default();
        assert_eq!(player.mod_data_get("a", "score"), None);
        player.mod_data_set("a", "score", "3").unwrap();
        player.mod_data_set("b", "score", "7").unwrap();
        assert_eq!(player.mod_data_get("a", "score"), Some("3"));
        assert_eq!(player.mod_data_get("b", "score"), Some("7"));
        player.mod_data_set("a", "score", "4").unwrap();
        assert_eq!(player.mod_data_get("a", "score"), Some("4"));
        assert_eq!(player.mod_data_keys("a"), vec!["score"]);
        assert!(player.mod_data_keys("c").is_empty());

        assert!(player.mod_data_remove("a", "score"));
        assert!(!player.mod_data_remove("a", "score"));
        assert!(!player.mod_data_remove("c", "score"));
        assert_eq!(player.mod_data_get("a", "score"), None);
        assert!(!player.mod_data.contains_key("a"), "an empty pack goes");
        assert_eq!(player.mod_data_get("b", "score"), Some("7"));
    }

    #[test]
    fn mod_data_refuses_what_is_over_its_quotas() {
        let mut player = Player::default();
        assert!(player.mod_data_set("a", "", "v").is_err());
        let long_key = "k".repeat(MOD_DATA_KEY_BYTES + 1);
        assert!(player.mod_data_set("a", &long_key, "v").is_err());
        let key = "k".repeat(MOD_DATA_KEY_BYTES);
        assert!(player.mod_data_set("a", &key, "v").is_ok());
        let long_value = "v".repeat(MOD_DATA_VALUE_BYTES + 1);
        assert!(player.mod_data_set("a", "x", &long_value).is_err());
        let value = "v".repeat(MOD_DATA_VALUE_BYTES);
        assert!(player.mod_data_set("a", "x", &value).is_ok());

        let mut full = Player::default();
        for i in 0..MOD_DATA_KEYS {
            full.mod_data_set("a", &i.to_string(), "v").unwrap();
        }
        assert!(full.mod_data_set("a", "one more", "v").is_err());
        assert!(
            full.mod_data_set("a", "0", "again").is_ok(),
            "an update fits"
        );
        assert!(full.mod_data_set("b", "other", "v").is_ok(), "per pack");
        assert_eq!(full.mod_data_keys("a").len(), MOD_DATA_KEYS);
    }

    #[test]
    fn mod_data_survives_ron_and_is_left_out_when_empty() {
        let player = Player::default();
        let text = ron::ser::to_string(&player).unwrap();
        assert!(!text.contains("mod_data"), "{text}");
        let back: Player = ron::de::from_str(&text).unwrap();
        assert!(back.mod_data.is_empty());

        let mut player = Player::default();
        player.mod_data_set("a", "score", "3").unwrap();
        player.mod_data_set("b", "score", "\"quoted\" 7").unwrap();
        let text = ron::ser::to_string(&player).unwrap();
        assert!(text.contains("mod_data"), "{text}");
        let back: Player = ron::de::from_str(&text).unwrap();
        assert_eq!(back.mod_data, player.mod_data);
        assert_eq!(back.mod_data_get("b", "score"), Some("\"quoted\" 7"));
    }
}
