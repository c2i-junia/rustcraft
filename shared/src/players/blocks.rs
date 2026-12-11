//! Breaking and placing blocks, run by the client (prediction) and by the server (authority).

use crate::{
    content::Behaviour,
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        hands::Hand,
        hunger::{EAT_MS, MAX_FOOD},
        inventory::OFFHAND_SLOT,
        melee::WeaponClass,
        movement::MAX_FRAME_DELTA_MS,
        sitting, Player, ViewMode,
    },
    vehicles::parts::PartKind,
    world::{
        decor::{bed_head_step, bed_other_half, painting_right, BED_HEAD},
        fire::fire_can_stay,
        fit_portal,
        furnace::smelting_result,
        global_block_to_chunk_pos,
        growth::{is_sapling, next_stage},
        join_placed_chest,
        liquid::{is_source, Liquid, LAVA, WATER},
        palette::{double_door_partner, hinged_right_when_placed},
        pearl::PearlThrow,
        power::{
            self,
            lines::{self, LineRefusal},
            PowerCell, PowerKind,
        },
        rails, raycast,
        signal::{self, state},
        zipline::{self, LinkRefusal},
        BannerPatterns, BlockData, BlockDirection, BlockHitbox, BlockId, BlockTransparency,
        ChunkMap, Container, DecorKind, Enchantment, FaceDirectionExt, Form, Furnace, ItemId,
        ItemStack, ItemType, MobKind, PortalColor, RaycastResponse, ServerMob, SignalKind, Tool,
        ToolKind, BREAK_PROGRESS_FULL,
    },
    HALF_BLOCK, HOTBAR_SLOTS, MAX_INVENTORY_SLOTS,
};
use bevy::{
    math::{IVec3, Vec3},
    prelude::Transform,
};

#[derive(Debug, Clone, Copy)]
pub enum CallerType {
    Client,
    Server,
}

impl CallerType {
    pub fn as_str(&self) -> &'static str {
        match self {
            CallerType::Client => "[CLIENT]",
            CallerType::Server => "[SERVER]",
        }
    }
}

/// How far from the centre of a block a player may break, place or use it.
pub const INTERACTION_DISTANCE: f32 = 5.0;
/// How far from the centre of the aimed block the portal gun shoots.
pub const PORTAL_GUN_REACH: f32 = 128.0;
/// Time the left button must be held on a block for one mining hit, a server tick.
pub const HIT_MS: u64 = 50;
/// The pause after a fire put out, or a block broken in creative, before the left button held
/// hits again, five server ticks as in Minecraft: a click puts out the fire, or breaks the
/// block, and does not go on into the block behind it.
pub const BREAK_DELAY_MS: u64 = 250;
/// Time between two blocks placed while the right button is held, four server ticks.
pub const PLACE_REPEAT_MS: u64 = 200;
/// The wait after a bucket was used: none ends but the release of the button, so that a bucket
/// acts once per press and never pours back at once what it just took.
const UNTIL_RELEASED_MS: u64 = u64::MAX;
const CUBE_SIZE: f32 = 1.0;

/// Why an interaction changed nothing.
#[derive(Debug, PartialEq)]
enum Refusal {
    /// The player aims at no block.
    NoTarget,
    TooFar {
        distance: f32,
    },
    Unbreakable(BlockId),
    /// The cell the new block would take already holds one.
    Occupied,
    /// The cell the new block would take is in terrain that is not loaded.
    ChunkNotLoaded,
    /// The new block would overlap the player.
    InsidePlayer,
    InvalidSlot(u32),
    EmptySlot(u32),
    NotABlock(ItemType),
    /// The aimed block is used by a right click, like a crafting table, unless the player
    /// sneaks.
    UsesBlock(BlockId),
    /// A vine hangs on the side of a block, never on its top or bottom.
    NotASide,
    /// The player has all its food, and eats nothing.
    NotHungry,
    /// The block only stands on a soil that is not there.
    NoSoil(BlockId),
    /// An empty bucket fills only from the source of a liquid.
    NotASource(BlockId),
    /// No portal fits on the wall around the aimed cell.
    NoRoom,
    /// A fire is lit only in the air, on a whole block or by a block that burns.
    FireWouldNotStay,
    /// The game mode of the player changes no block (`GameMode::may_build`).
    MayNotBuild,
    /// The cell is outside the build zones a mod gave the player (`Player::may_build_at`).
    OutsideBuildZones,
    /// A zipline cable is used on a zipline post only.
    NotAPost,
    /// The cable cannot be strung between the two posts (`zipline::may_link`).
    Zipline(LinkRefusal),
    /// A wire spool is used on a power pole only.
    NotAPole,
    /// The line cannot be strung between the two poles (`power::lines::may_link`).
    Line(LineRefusal),
    /// No free accessory slot takes the accessory held (`Inventory::free_accessory_slot`).
    NoFreeSlot,
    /// A game lent the player its accessories, which locks their slots
    /// (`Inventory::accessories_locked`).
    AccessoriesLocked,
    /// The player already used a harness buckle of this kind (`Inventory::use_buckle`).
    BuckleUsed(ItemId),
    /// The player threw a rift pearl too short a time ago (`Player::pearl_wait_ms`).
    Recharging,
    /// The rules of the world forbid it (`WorldRules::rift_pearls`).
    Forbidden,
}

/// A refused interaction, and the block a client may have predicted a change at.
#[derive(Debug, PartialEq)]
struct Refused {
    reason: Refusal,
    predicted_at: Option<IVec3>,
}

impl Refused {
    fn at(position: IVec3, reason: Refusal) -> Self {
        Self {
            reason,
            predicted_at: Some(position),
        }
    }
}

/// A block a player broke. Its items are not given to the player: the server drops them.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenBlock {
    pub position: IVec3,
    pub block: BlockId,
    /// What a broken chest held, dropped with it. A client only knows the contents of the
    /// chest its player has open.
    pub contents: Option<Container>,
    /// What a broken furnace held, dropped with it, as `contents`.
    pub furnace: Option<Furnace>,
    /// Whether the block drops its items: a block that needs a tool, like stone, drops nothing
    /// when broken without it. What a chest or a furnace held drops in any case.
    pub harvested: bool,
}

/// A mob a player made appear with a spawn egg. The server adds it to the world.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnedMob {
    pub kind: MobKind,
    /// The middle of its hitbox, that of its kind.
    pub position: Vec3,
    /// The size of a giant, in blocks (`ItemId::spawned_size`): its native size when none.
    pub size: Option<f32>,
}

/// A shot of the portal gun, placed or refused, which the players see fly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortalShot {
    /// Where the aim ray starts: the camera in first person, the player in third.
    pub from: Vec3,
    /// Where the ray meets the face of the aimed block, or, with no block aimed at, the point
    /// `PORTAL_GUN_REACH` along it.
    pub to: Vec3,
    pub color: PortalColor,
    /// Whether the shot put its portal there.
    pub placed: bool,
}

/// A right click on a `Scripted` block, which the server hands to the mod of its pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsedBlock {
    /// The block clicked.
    pub pos: IVec3,
    /// The hotbar slot selected, whose item the player held.
    pub slot: u32,
}

/// A right click of a player holding an item a mod registered (`Player::scripted_items`), which
/// the server hands to that mod in place of what the item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsedItem {
    pub item: ItemId,
    /// The block aimed at within reach, if any, and the cell against its aimed face, where a
    /// block would be placed.
    pub target: Option<IVec3>,
    pub against: Option<IVec3>,
}

/// A harness buckle a player used (`accessories::BUCKLES`), which the client tells it of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuckleUse {
    /// It opened one more passive slot, and was taken from the hand.
    Opened(ItemId),
    /// A buckle of its kind was used before: it is kept.
    AlreadyUsed(ItemId),
}

/// What the block interactions of one input did that the server acts upon.
#[derive(Debug, Default, PartialEq)]
pub struct BlockInteractions {
    pub broken: Vec<BrokenBlock>,
    pub spawned: Vec<SpawnedMob>,
    /// The full bucket a player filled and had no room for: the server drops it.
    pub dropped: Vec<ItemStack>,
    /// The signs a player reads, and the bedrolls it lies on or the respawn beacons it uses.
    pub signs: Vec<IVec3>,
    pub bedrolls: Vec<IVec3>,
    /// The frames of maps the player clicked, to put the held map on or take the one there.
    pub frames: Vec<IVec3>,
    /// The photo frames the player clicked, to hang the held print on or take the one there
    /// (`world::photos`).
    pub photo_frames: Vec<IVec3>,
    /// The item frames and the flower pots the player clicked, to put the held item in, turn
    /// the item shown or take the plant back (`decor`).
    pub displays: Vec<IVec3>,
    /// The banners the player placed with patterns dyed on them, which the server keeps.
    pub banners: Vec<(IVec3, BannerPatterns)>,
    /// The hotbar slots of the empty maps the player used, which the server draws.
    pub drawn_maps: Vec<u32>,
    /// The saplings given compost, which the server may grow into their tree at once.
    pub fertilized: Vec<IVec3>,
    /// What the player placed, from its hand.
    pub placed: Vec<ItemId>,
    /// The cells it placed a block in (the lower one of a door, the left one of a canvas), which
    /// the server tells the mods of (`mods::ModEvents`).
    pub placed_at: Vec<IVec3>,
    /// The shots of the portal gun, which the server tells the other players of.
    pub shots: Vec<PortalShot>,
    /// The `Scripted` blocks the player clicked, which the server hands to the mods.
    pub used: Vec<UsedBlock>,
    /// The right clicks with the items of the mods, which the server hands to them.
    pub used_items: Vec<UsedItem>,
    /// The harness buckles the player used, or tried to.
    pub buckles: Vec<BuckleUse>,
    /// The rift pearl the player threw, which the server makes fly.
    pub pearl: Option<PearlThrow>,
}

/// Breaks and places the blocks `action` asks for, or uses a spawn egg or a bucket, and returns
/// the blocks it broke, the mobs it made appear and what the player had no room for. With the
/// portal gun in the selected slot, it shoots portals instead.
pub fn simulate_player_block_interactions(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    caller_type: CallerType,
) -> BlockInteractions {
    // The server restates the cell the client predicted an edit in, whatever it does there: a
    // refusal, another face hit, a mob or a player before it, a block the client did not know
    // of. The client's ledger settles its edit on it (`PlayerFrameInput::predicted_block`)
    if let (Some(cell), CallerType::Server) = (action.predicted_block, caller_type) {
        world_map.touch_block(cell);
    }
    // A sleeper and a spectator touch nothing
    if player.sleeping.is_some() || player.game_mode.is_spectator() {
        return BlockInteractions::default();
    }
    let shots = portal_shots(player, action);
    if held_item(player, action) == Some(ItemId::PortalGun) && player.game_mode.may_build() {
        let mut fired = Vec::new();
        for color in shots {
            let (shot, refusal) = shoot_portal(player, world_map, action, color);
            fired.push(shot);
            let Some(reason) = refusal else {
                continue;
            };
            log::debug!(
                "{} Player {} could not shoot a {color:?} portal: {reason:?}",
                caller_type.as_str(),
                player.id,
            );
            // As for a block, the server sends the portals again to correct a prediction
            if let CallerType::Server = caller_type {
                world_map.portals_mut().touch();
            }
        }
        return BlockInteractions {
            shots: fired,
            ..Default::default()
        };
    }

    let mut broken = Vec::new();
    let mut spawned = Vec::new();
    let mut dropped = Vec::new();
    let mut placed = Vec::new();
    let mut placed_at = Vec::new();
    let (mut signs, mut bedrolls, mut fertilized) = (Vec::new(), Vec::new(), Vec::new());
    let (mut frames, mut drawn_maps) = (Vec::new(), Vec::new());
    let mut photo_frames = Vec::new();
    let (mut displays, mut banners) = (Vec::new(), Vec::new());
    let mut used = Vec::new();
    let mut used_items = Vec::new();
    let mut buckles = Vec::new();
    let mut pearl = None;
    // Both count the time the button is held, so that a block takes as long to break, and
    // blocks are placed as often, at any frame rate.
    let hits = mining_hits(player, action);
    let may_place = place_ready(player, action);
    // A food is eaten while the right button is held on it (`chew`): let go, or another item
    // in hand, and it is to start over
    let eating = action.is_pressed(NetworkAction::RightClick)
        && held_item(player, action).is_some_and(|held| held.food_value().is_some());
    if !eating {
        player.eat_ms = 0;
    }
    for network_action in &action.inputs {
        // The hand whose item a right click uses: the main one, but for a block placed from the
        // off hand (`placing_slot`)
        let mut hand = Hand::Main;
        let (verb, outcome) = match network_action {
            NetworkAction::LeftClick if hits == 0 => continue,
            NetworkAction::LeftClick if !player.game_mode.may_build() => (
                "break a block",
                Err(Refused {
                    reason: Refusal::MayNotBuild,
                    predicted_at: None,
                }),
            ),
            // A hit puts out the fire aimed at, whatever is held, before it reaches a block
            NetworkAction::LeftClick if put_out_fire(player, world_map, action) => continue,
            // In creative, a sword, a spear, a mace or a dagger strikes the mobs and players
            // only: it starts no break, nor its cracks, but on a bed, which it breaks as a hand
            // would (`WeaponClass::breaks_blocks`)
            NetworkAction::LeftClick
                if !WeaponClass::of(held_item(player, action)).breaks_blocks(player.game_mode)
                    && !aims_at_bed(player, world_map, action) =>
            {
                continue
            }
            NetworkAction::LeftClick => (
                "break a block",
                break_block(player, world_map, action, hits).map(|block| broken.extend(block)),
            ),
            NetworkAction::RightClick if !may_place => continue,
            // A bow being drawn uses nothing it is swept over
            NetworkAction::RightClick if player.bow_draw_ms > 0 || player.shield_ms > 0 => continue,
            // An item of a mod does what its mod says, on the server, whatever is aimed at: both
            // sides change nothing here
            NetworkAction::RightClick
                if held_item(player, action)
                    .is_some_and(|item| player.scripted_items.contains(&item)) =>
            {
                used_items.extend(used_item(player, world_map, action));
                player.place_wait_ms = UNTIL_RELEASED_MS;
                player.hand_uses.count(Hand::Main);
                continue;
            }
            NetworkAction::RightClick
                if use_block(
                    player,
                    world_map,
                    action,
                    &mut dropped,
                    &mut signs,
                    &mut bedrolls,
                    &mut frames,
                    &mut photo_frames,
                    &mut displays,
                    &mut fertilized,
                    &mut used,
                ) =>
            {
                player.place_wait_ms = UNTIL_RELEASED_MS;
                player.hand_uses.count(Hand::Main);
                continue;
            }
            NetworkAction::RightClick => match held_item(player, action) {
                // The rest of what a right click does changes the world, but eating, drinking
                // and drawing a bow, a shield or a rod
                Some(
                    ItemId::Bucket
                    | ItemId::WaterBucket
                    | ItemId::LavaBucket
                    | ItemId::FlintAndSteel
                    | ItemId::PortalGun,
                ) if !player.game_mode.may_build() => {
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    continue;
                }
                Some(ItemId::Bucket) => (
                    "fill a bucket",
                    fill_bucket(player, world_map, action).map(|left| {
                        dropped.extend(left);
                        player.place_wait_ms = UNTIL_RELEASED_MS
                    }),
                ),
                Some(ItemId::WaterBucket) => (
                    "pour a bucket",
                    pour_liquid(player, world_map, action, WATER)
                        .map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                Some(ItemId::LavaBucket) => (
                    "pour a bucket",
                    pour_liquid(player, world_map, action, LAVA)
                        .map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                Some(food) if food.food_value().is_some() => match chew(player, action) {
                    Ok(false) => continue,
                    Ok(true) => (
                        "eat",
                        eat(player, action).map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                    ),
                    Err(refused) => {
                        player.place_wait_ms = UNTIL_RELEASED_MS;
                        ("eat", Err(refused))
                    }
                },
                // `bow::draw_bow` draws them, `shield::raise_shield` raises it; the server casts
                // and draws in a fishing rod (`server::mob::fishing`)
                Some(
                    ItemId::Bow
                    | ItemId::Crossbow
                    | ItemId::ThrowingAxe
                    | ItemId::Shield
                    | ItemId::FishingRod,
                ) => continue,
                // Thrown, whatever is aimed at: the server makes it fly
                Some(ItemId::RiftPearl) => {
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    (
                        "throw a rift pearl",
                        throw_pearl(player, action).map(|thrown| pearl = Some(thrown)),
                    )
                }
                // An accessory works only worn: used in the hand, it goes to its slot
                Some(item) if item.accessory().is_some() => (
                    "wear an accessory",
                    wear_accessory(player, action)
                        .map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                // A harness buckle opens a passive slot, once per kind
                Some(item) if item.is_buckle() => {
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    (
                        "use a harness buckle",
                        use_buckle(player, action, &mut buckles),
                    )
                }
                Some(ItemId::MilkBucket) => (
                    "drink milk",
                    drink_milk(player, action).map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                Some(ItemId::GlassVial) => (
                    "fill a vial",
                    fill_vial(player, world_map, action).map(|left| {
                        dropped.extend(left);
                        player.place_wait_ms = UNTIL_RELEASED_MS
                    }),
                ),
                // `bow::draw_bow` swings it back, as a throwing axe
                Some(potion) if potion.is_splash_potion() => continue,
                Some(potion) if potion.potion().is_some() => (
                    "drink a potion",
                    drink_potion(player, action).map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                // The server draws it, as it gives it an id
                Some(ItemId::EmptyMap) => {
                    drawn_maps.push(action.hotbar_slot);
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    player.hand_uses.count(Hand::Main);
                    continue;
                }
                Some(ItemId::FlintAndSteel) => (
                    "light a fire",
                    light_fire(player, world_map, action)
                        .map(|()| player.place_wait_ms = UNTIL_RELEASED_MS),
                ),
                // Nothing to place: the press is not spent, as a refused placement's, and may
                // still catch a cable (`zipline`) or raise a shield
                _ if !player.game_mode.may_build() => continue,
                // Done or not, the press is spent: it catches no cable (`zipline`)
                Some(ItemId::ZiplineCable) => {
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    let strung = string_cable(player, world_map, action);
                    if strung.is_err() {
                        // As for a portal, the server tells the ziplines again, to correct a
                        // client that strung one
                        if let CallerType::Server = caller_type {
                            world_map.ziplines_mut().touch();
                        }
                    }
                    ("string a zipline", strung)
                }
                // As a zipline cable, the press spent whatever comes of it
                Some(ItemId::WireSpool) => {
                    player.place_wait_ms = UNTIL_RELEASED_MS;
                    let strung = string_line(player, world_map, action, &mut dropped);
                    // Whatever comes of it, the server tells the lines again: a client may have
                    // predicted a line it did not string, its first pole gone since
                    if let CallerType::Server = caller_type {
                        world_map.power_lines_mut().touch();
                    }
                    ("string a power line", strung)
                }
                _ => {
                    let slot = placing_slot(player, action);
                    hand = Hand::of_slot(slot);
                    let stack = player.inventory.inner.get(&slot);
                    let held = stack.map(|stack| stack.item_id);
                    let held_type = stack.map(|stack| stack.item_type);
                    (
                        "place a block",
                        place_block(player, world_map, action, slot).map(|(mob, at)| {
                            placed.extend(held);
                            spawned.extend(mob);
                            if let Some(at) = at {
                                placed_at.push(at);
                                // A sign just placed is written on at once
                                if world_map
                                    .get_block(at)
                                    .is_some_and(|b| b.id == BlockId::Sign)
                                {
                                    signs.push(at);
                                }
                                // The patterns of a banner stay with it
                                if let Some(ItemType::Banner { patterns }) = held_type {
                                    if !patterns.is_empty() {
                                        banners.push((at, patterns));
                                    }
                                }
                            }
                            player.place_wait_ms = PLACE_REPEAT_MS
                        }),
                    )
                }
            },
            _ => continue,
        };
        if *network_action == NetworkAction::RightClick && outcome.is_ok() {
            player.hand_uses.count(hand);
        }
        let Err(refused) = outcome else {
            continue;
        };
        log::debug!(
            "{} Player {} could not {verb}: {:?}",
            caller_type.as_str(),
            player.id,
            refused.reason
        );
        // The server re-states the block to the clients, which corrects whatever one of them
        // predicted there. A client has nobody to correct, so it does nothing.
        if let (Some(position), CallerType::Server) = (refused.predicted_at, caller_type) {
            world_map.touch_block(position);
        }
    }
    BlockInteractions {
        broken,
        spawned,
        dropped,
        signs,
        bedrolls,
        frames,
        photo_frames,
        displays,
        banners,
        drawn_maps,
        fertilized,
        placed,
        placed_at,
        shots: Vec::new(),
        used,
        used_items,
        buckles,
        pearl,
    }
}

/// Throws the rift pearl in the selected slot where the player looks, with its own speed
/// added: one is used, but in creative, and the player waits `Player::pearl_cooldown_ms`
/// before the next.
fn throw_pearl(player: &mut Player, action: &PlayerFrameInput) -> Result<PearlThrow, Refused> {
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    if player.forbidden_moves.rift_pearls {
        return Err(refused(Refusal::Forbidden));
    }
    if player.pearl_wait_ms > 0 {
        return Err(refused(Refusal::Recharging));
    }
    if held_item(player, action) != Some(ItemId::RiftPearl) {
        return Err(refused(Refusal::EmptySlot(action.hotbar_slot)));
    }
    if !player.game_mode.is_creative() {
        player
            .inventory
            .remove_item_from_stack(action.hotbar_slot, 1);
    }
    player.pearl_wait_ms = player.pearl_cooldown_ms;
    let (_, direction) = raycast::aim_ray(&action.camera, &player.position, action.view_mode);
    Ok(PearlThrow {
        direction,
        carried: player.velocity,
    })
}

/// Uses the harness buckle in the hand (`Inventory::use_buckle`): it opens one more passive slot
/// for good, and one is taken from the hand. One of a kind already used is refused, and kept.
fn use_buckle(
    player: &mut Player,
    action: &PlayerFrameInput,
    buckles: &mut Vec<BuckleUse>,
) -> Result<(), Refused> {
    let slot = action.hotbar_slot;
    let Some(&stack) = player.inventory.inner.get(&slot) else {
        return Err(Refused {
            reason: Refusal::EmptySlot(slot),
            predicted_at: None,
        });
    };
    let buckle = stack.item_id;
    if !player.inventory.use_buckle(buckle) {
        buckles.push(BuckleUse::AlreadyUsed(buckle));
        return Err(Refused {
            reason: Refusal::BuckleUsed(buckle),
            predicted_at: None,
        });
    }
    player.inventory.remove_item_from_stack(slot, 1);
    buckles.push(BuckleUse::Opened(buckle));
    Ok(())
}

/// Puts the accessory in the hand in the first free slot that takes it
/// (`Inventory::free_accessory_slot`), as a shift-click would: a grapple, a rune or the ice axes
/// work only from there. Nothing happens when no such slot is free, or while a game lent the
/// accessories.
fn wear_accessory(player: &mut Player, action: &PlayerFrameInput) -> Result<(), Refused> {
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    let slot = action.hotbar_slot;
    let Some(&stack) = player.inventory.inner.get(&slot) else {
        return Err(refused(Refusal::EmptySlot(slot)));
    };
    if player.inventory.accessories_locked() {
        return Err(refused(Refusal::AccessoriesLocked));
    }
    let Some(worn) = player.inventory.free_accessory_slot(stack.item_id) else {
        return Err(refused(Refusal::NoFreeSlot));
    };
    player.inventory.inner.remove(&slot);
    player.inventory.inner.insert(worn, stack);
    Ok(())
}

/// Uses the zipline cable in the hand on the post aimed at: the first post it is used on is
/// kept (`Player::cable_from`), and the next one is strung to it (`zipline::may_link`), which
/// takes a cable from the hand. A refusal keeps the post aimed at as the first of the next
/// cable.
fn string_cable(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
) -> Result<(), Refused> {
    let target = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })?;
    let post = target.position;
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    let is_post = |cell| world_map.get_block(cell).map(|b| b.id) == Some(BlockId::ZiplinePost);
    if !is_post(post) {
        return Err(refused(Refusal::NotAPost));
    }
    if !player.may_build_at(post) {
        return Err(refused(Refusal::OutsideBuildZones));
    }
    let from = match player.cable_from.replace(post) {
        Some(from) if from != post && is_post(from) => from,
        _ => return Ok(()),
    };
    let line = zipline::may_link(world_map, from, post)
        .map_err(|refusal| refused(Refusal::Zipline(refusal)))?;
    world_map.ziplines_mut().insert(line);
    player.cable_from = None;
    player
        .inventory
        .remove_item_from_stack(action.hotbar_slot, 1);
    Ok(())
}

/// Uses the wire spool in the hand on the power pole aimed at, as a zipline cable on a post
/// (`string_cable`): the first pole it is used on is kept (`Player::cable_from`), and the next
/// one is strung to it (`power::lines::may_link`), which takes a spool from the hand. Used on two
/// poles already linked, it takes their line down and gives the spool back, to `dropped` if the
/// inventory has no room. A refusal keeps the pole aimed at as the first of the next line.
fn string_line(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    dropped: &mut Vec<ItemStack>,
) -> Result<(), Refused> {
    let target = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })?;
    let pole = target.position;
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    let is_pole = |cell| world_map.get_block(cell).map(|b| b.id) == Some(BlockId::PowerPole);
    if !is_pole(pole) {
        return Err(refused(Refusal::NotAPole));
    }
    if !player.may_build_at(pole) {
        return Err(refused(Refusal::OutsideBuildZones));
    }
    let from = match player.cable_from.replace(pole) {
        Some(from) if from != pole && is_pole(from) => from,
        _ => return Ok(()),
    };
    let line = lines::may_link(world_map, from, pole)
        .map_err(|refusal| refused(Refusal::Line(refusal)))?;
    player.cable_from = None;
    if world_map.power_lines_mut().insert(line) {
        player
            .inventory
            .remove_item_from_stack(action.hotbar_slot, 1);
        return Ok(());
    }
    world_map.power_lines_mut().remove(&line);
    let spool = ItemStack {
        item_id: ItemId::WireSpool,
        item_type: ItemId::WireSpool.get_default_type(),
        nb: 1,
    };
    if player.inventory.add_item_to_inventory(spool) > 0 {
        dropped.push(spool);
    }
    Ok(())
}

/// The right click of `player` with the item of a mod it holds, and what it aims at.
fn used_item(player: &Player, world_map: &ChunkMap, action: &PlayerFrameInput) -> Option<UsedItem> {
    let item = held_item(player, action)?;
    let target = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })
    .ok();
    Some(UsedItem {
        item,
        target: target.as_ref().map(|target| target.position),
        against: target.map(|target| target.position + target.face.to_ivec3()),
    })
}

/// Mining hits the time held in `action` adds up to; what is left of it is kept for the next
/// input. A pause (`Player::mining_wait_ms`) gives no hit, and ends with one. Releasing the
/// left button drops the time held and the pause.
fn mining_hits(player: &mut Player, action: &PlayerFrameInput) -> u8 {
    if !action.is_pressed(NetworkAction::LeftClick) {
        player.mining_carry_ms = 0;
        player.mining_at = None;
        player.mining_carry_steps = 0;
        player.mining_wait_ms = 0;
        return 0;
    }
    let delta_ms = action.delta_ms.min(MAX_FRAME_DELTA_MS);
    if player.mining_wait_ms > 0 {
        if delta_ms < player.mining_wait_ms {
            player.mining_wait_ms -= delta_ms;
            return 0;
        }
        // The pause ends with a hit, and the time held past it counts from there
        let past = delta_ms - player.mining_wait_ms;
        player.mining_wait_ms = 0;
        player.mining_carry_ms = past % HIT_MS;
        return (1 + past / HIT_MS) as u8;
    }
    player.mining_carry_ms += delta_ms;
    let hits = player.mining_carry_ms / HIT_MS;
    player.mining_carry_ms %= HIT_MS;
    // At most (HIT_MS - 1 + MAX_FRAME_DELTA_MS) / HIT_MS, 2 hits
    hits as u8
}

/// Puts out the fire the player aims at, or the one burning against the aimed face of the
/// block it aims at, as in Minecraft: one hit does, whatever is held, in survival as in
/// creative. It drops nothing, wears no tool, and the block behind it takes no hit: the button
/// held hits again after `BREAK_DELAY_MS`. Returns whether it put one out.
fn put_out_fire(player: &mut Player, world_map: &mut ChunkMap, action: &PlayerFrameInput) -> bool {
    let Ok(target) = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    }) else {
        return false;
    };
    let burning = |at: IVec3| {
        world_map
            .get_block(at)
            .is_some_and(|block| block.id == BlockId::Fire)
    };
    let Some(fire) = [target.position, target.position + target.face.to_ivec3()]
        .into_iter()
        .find(|&at| burning(at) && player.may_build_at(at))
    else {
        return false;
    };
    world_map.remove_block(fire);
    player.mining_at = None;
    player.mining_carry_steps = 0;
    player.mining_wait_ms = BREAK_DELAY_MS;
    true
}

/// Whether the right button in `action` may place a block: at once when pressed, then once per
/// `PLACE_REPEAT_MS` while held. Releasing it drops the wait.
fn place_ready(player: &mut Player, action: &PlayerFrameInput) -> bool {
    if !action.is_pressed(NetworkAction::RightClick) {
        player.place_wait_ms = 0;
        return false;
    }
    player.place_wait_ms = player
        .place_wait_ms
        .saturating_sub(action.delta_ms.min(MAX_FRAME_DELTA_MS));
    player.place_wait_ms == 0
}

/// The block the player aims at through `camera`, holding `held`: an empty bucket aims at the
/// sources of the liquids too, any other item through them. The portal gun aims further than
/// the rest.
pub fn aim(
    world_map: &ChunkMap,
    camera: &Transform,
    player_position: &Vec3,
    view_mode: ViewMode,
    held: Option<ItemId>,
) -> Option<RaycastResponse> {
    match held {
        Some(ItemId::Bucket | ItemId::Boat | ItemId::GlassVial) => {
            raycast::raycast_to_source(world_map, camera, player_position, view_mode)
        }
        Some(ItemId::PortalGun) => {
            raycast::raycast_far(world_map, camera, player_position, view_mode)
        }
        _ => raycast::raycast(world_map, camera, player_position, view_mode),
    }
}

/// The colours the portal gun shoots in `action`, whatever the player holds: blue when the left
/// button is down and was not in the previous input, orange likewise for the right one.
fn portal_shots(player: &mut Player, action: &PlayerFrameInput) -> Vec<PortalColor> {
    let held = [NetworkAction::LeftClick, NetworkAction::RightClick]
        .map(|button| action.is_pressed(button));
    let shots = [PortalColor::Blue, PortalColor::Orange]
        .into_iter()
        .zip(held.into_iter().zip(player.portal_triggers_held))
        .filter(|(_, (now, before))| *now && !before)
        .map(|(color, _)| color)
        .collect();
    player.portal_triggers_held = held;
    shots
}

/// Puts the portal of colour `color` of the player where its shot hits a block, on a wall, a
/// floor or a ceiling, `fit_portal`. Returns the shot, and why it put no portal if it did not.
fn shoot_portal(
    player: &Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    color: PortalColor,
) -> (PortalShot, Option<Refusal>) {
    let (origin, direction) = raycast::aim_ray(&action.camera, &player.position, action.view_mode);
    let mut shot = PortalShot {
        from: origin,
        to: origin + direction * PORTAL_GUN_REACH,
        color,
        placed: false,
    };
    let Some(target) = aim(
        world_map,
        &action.camera,
        &player.position,
        action.view_mode,
        held_item(player, action),
    ) else {
        return (shot, Some(Refusal::NoTarget));
    };
    // The point where the ray meets the plane of the aimed face, which a wall block fills
    let normal = target.face.to_ivec3();
    let axis = normal.abs().max_position();
    let plane = (target.position[axis] + normal[axis].max(0)) as f32;
    let hit = origin + direction * (plane - origin[axis]) / direction[axis];
    shot.to = hit;

    // Measured as the reach of a block (`aimed_block`)
    let distance = (target.position.as_vec3() + HALF_BLOCK).distance(player.position);
    if distance > PORTAL_GUN_REACH {
        return (shot, Some(Refusal::TooFar { distance }));
    }
    let Some(portal) = fit_portal(
        world_map,
        world_map.portals(),
        player.id,
        color,
        target.position,
        target.face,
        hit,
        direction,
    ) else {
        return (shot, Some(Refusal::NoRoom));
    };
    world_map.portals_mut().insert(portal);
    shot.placed = true;
    (shot, None)
}

/// The block the player aims at with the item it holds, if it is within `reach` of its centre.
/// An out of reach refusal names `predicted_at(target)` as the block to re-state.
fn aimed_block(
    player: &Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
    reach: f32,
    predicted_at: impl Fn(&RaycastResponse) -> IVec3,
) -> Result<RaycastResponse, Refused> {
    let target = aim(
        world_map,
        &action.camera,
        &player.position,
        action.view_mode,
        held_item(player, action),
    )
    .ok_or(Refused {
        reason: Refusal::NoTarget,
        predicted_at: None,
    })?;

    let distance = (target.position.as_vec3() + HALF_BLOCK).distance(player.position);
    if distance > reach {
        return Err(Refused::at(
            predicted_at(&target),
            Refusal::TooFar { distance },
        ));
    }
    Ok(target)
}

/// Whether `stack` is placed by a right click: a block, a banner, or what brings a mob.
fn places(stack: &ItemStack) -> bool {
    matches!(
        stack.item_type,
        ItemType::Block(_) | ItemType::Banner { .. }
    ) || stack.item_id.spawned_mob().is_some()
}

/// Whether what the selected hotbar slot holds is placed by a right click (`places`).
pub fn holds_what_places(player: &Player, action: &PlayerFrameInput) -> bool {
    action.hotbar_slot < HOTBAR_SLOTS
        && player
            .inventory
            .inner
            .get(&action.hotbar_slot)
            .is_some_and(places)
}

/// The slot a right click places from: the selected hotbar slot, else, when what it holds is
/// placed by no click (nothing, a tool), the off hand, as a torch held there while mining.
pub fn placing_slot(player: &Player, action: &PlayerFrameInput) -> u32 {
    let inner = &player.inventory.inner;
    let main = inner
        .get(&action.hotbar_slot)
        .filter(|_| action.hotbar_slot < HOTBAR_SLOTS);
    if main.is_none_or(|stack| !places(stack)) && inner.get(&OFFHAND_SLOT).is_some_and(places) {
        OFFHAND_SLOT
    } else {
        action.hotbar_slot
    }
}

/// The item in the selected hotbar slot.
pub fn held_item(player: &Player, action: &PlayerFrameInput) -> Option<ItemId> {
    if action.hotbar_slot >= MAX_INVENTORY_SLOTS {
        return None;
    }
    Some(player.inventory.inner.get(&action.hotbar_slot)?.item_id)
}

/// Whether the player aims at a bed, which even a sword breaks.
fn aims_at_bed(player: &Player, world_map: &ChunkMap, action: &PlayerFrameInput) -> bool {
    aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })
    .ok()
    .and_then(|target| world_map.get_block(target.position))
    .is_some_and(|block| block.id.is_bedroll())
}

/// Whether a left click of `player` in `action` breaks the block it aims at, or cracks it: one
/// within reach, where it may build, that the held item breaks (in creative, a sword, a spear, a
/// mace or a dagger only a bed, `WeaponClass::breaks_blocks`) and that breaks at all. The held blow of the
/// duel does not charge on it (`fencing::Hands::breaks`): an axe held on a tree chops the tree.
pub(crate) fn aims_at_breakable(
    player: &Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> bool {
    if !player.game_mode.may_build() {
        return false;
    }
    let Ok(target) = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    }) else {
        return false;
    };
    let Some(block) = world_map.get_block(target.position) else {
        return false;
    };
    if !player.may_build_at(target.position)
        || !WeaponClass::of(held_item(player, action)).breaks_blocks(player.game_mode)
            && !block.id.is_bedroll()
    {
        return false;
    }
    let tool = held_tool(player, action);
    let speed = tool.map_or(1, |tool| held_speed(player, action, tool));
    block.id.break_hits(tool, speed).is_some()
}

/// The tool in the selected hotbar slot, if it holds one.
fn held_tool(player: &Player, action: &PlayerFrameInput) -> Option<Tool> {
    held_item(player, action)?.tool()
}

/// The speed of the `tool` in the selected hotbar slot, its enchantments included.
fn held_speed(player: &Player, action: &PlayerFrameInput, tool: Tool) -> u8 {
    let stack = player.inventory.inner.get(&action.hotbar_slot);
    stack.map_or(tool.speed, |stack| stack.mining_speed(tool.speed))
}

/// Whether the block is a crop ready to be reaped.
fn is_ripe_crop(id: BlockId) -> bool {
    matches!(
        id,
        BlockId::RipeRye | BlockId::RipeCarrots | BlockId::RipePotatoes
    )
}

/// Breaks the ripe crops within `reach` of `centre` along x and z, on its level, but `centre`:
/// the reaping of a hoe (`Enchantment::Reaping`).
fn reap_around(world_map: &mut ChunkMap, centre: IVec3, reach: i32) -> Vec<BrokenBlock> {
    let mut reaped = Vec::new();
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            let position = centre + IVec3::new(dx, 0, dz);
            let Some(crop) = world_map.get_block(position).map(|block| block.id) else {
                continue;
            };
            if position == centre || !is_ripe_crop(crop) {
                continue;
            }
            world_map.remove_block(position);
            reaped.push(BrokenBlock {
                position,
                block: crop,
                contents: None,
                furnace: None,
                harvested: true,
            });
        }
    }
    reaped
}

/// `hits` hits on the aimed block: it breaks once it took as many hits as its hardness and the
/// held tool give it (`BlockId::break_hits`), and is returned then. Its crack (`ChunkMap::crack`,
/// an overlay of the blocks: a hit changes no block) counts the part of the break done, out of
/// `BREAK_PROGRESS_FULL`, by the player. A held tool wears out by breaking blocks. The hits left
/// over by a broken block are lost, and never reach the block behind it.
fn break_block(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    hits: u8,
) -> Result<Vec<BrokenBlock>, Refused> {
    let position = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })?
    .position;
    if !player.may_build_at(position) {
        return Err(Refused::at(position, Refusal::OutsideBuildZones));
    }

    let Some(block) = world_map.get_block(position).copied() else {
        return Err(Refused::at(position, Refusal::NoTarget));
    };
    let tool = held_tool(player, action);
    let speed = tool.map_or(1, |tool| held_speed(player, action, tool));
    let Some(break_hits) = block.id.break_hits(tool, speed) else {
        return Err(Refused::at(position, Refusal::Unbreakable(block.id)));
    };
    // In creative, as in Minecraft, any block that breaks breaks at the first hit
    let break_hits = if player.game_mode.is_creative() {
        1
    } else {
        break_hits
    };

    // The steps of progress the hits make, and the part of a step they leave for the next ones
    // on the same block
    if player.mining_at != Some(position) {
        player.mining_at = Some(position);
        player.mining_carry_steps = 0;
    }
    let work = u32::from(BREAK_PROGRESS_FULL) * u32::from(hits) + player.mining_carry_steps;
    player.mining_carry_steps = work % break_hits;
    let progress = u32::from(world_map.cracks().progress(position)) + work / break_hits;
    if progress < u32::from(BREAK_PROGRESS_FULL) {
        world_map.set_crack(position, progress as u8, Some(player.id));
        return Ok(Vec::new());
    }
    player.mining_at = None;
    player.mining_carry_steps = 0;
    // In creative, the button held breaks the next block after a pause only
    if player.game_mode.is_creative() {
        player.mining_wait_ms = BREAK_DELAY_MS;
    }

    let harvested = block.id.is_harvested_by(tool);
    // Like in Minecraft, the plants that break at once do not wear a tool out
    if let Some(tool) = tool {
        if block.id.get_visibility() != BlockTransparency::Decoration {
            player.wear_tool(action.hotbar_slot, tool.wear_per_block);
        }
    }
    let contents = world_map.take_container(position);
    let furnace = world_map.take_furnace(position);
    remove_broken_block(world_map, position, &block);
    let mut broken = vec![BrokenBlock {
        position,
        block: block.id,
        contents,
        furnace,
        harvested,
    }];
    // A hoe of reaping reaps the ripe crops around a ripe crop it breaks
    if is_ripe_crop(block.id) {
        let reaping = player
            .inventory
            .inner
            .get(&action.hotbar_slot)
            .map_or(0, |hoe| hoe.enchantment_level(Enchantment::Reaping));
        broken.extend(reap_around(world_map, position, reaping as i32));
    }
    for (next, held) in fall_held_blocks(world_map, position) {
        broken.push(BrokenBlock {
            position: next,
            block: held.id,
            contents: None,
            furnace: None,
            harvested: held.id.is_harvested_by(None),
        });
    }
    Ok(broken)
}

/// Takes away `block`, broken at `position`, as a player breaks it, but for what it holds and
/// drops: a plant of the sea leaves the water it grew in, and the other half of a canvas, a bed
/// or a door goes with it, dropping nothing, so that it drops once.
pub fn remove_broken_block(world_map: &mut ChunkMap, position: IVec3, block: &BlockData) {
    world_map.remove_block(position);
    // A plant of the sea leaves the water it grew in
    if block.id.is_submerged() {
        world_map.set_block(
            position,
            BlockData::new(BlockId::Water, BlockDirection::Front),
        );
    }
    // The other half of a canvas of two blocks goes with it
    if let Some((other_half, step)) = block.id.other_painting_half(block.direction) {
        if world_map
            .get_block(position + step)
            .is_some_and(|half| half.id == other_half)
        {
            world_map.remove_block(position + step);
        }
    }
    // The other half of a bed goes with it, and drops nothing: the bed drops once
    if let Some(other) = bed_other_half(position, block, |at| world_map.get_block(at).copied()) {
        world_map.remove_block(other);
    }
    // The other half of a door goes with it
    if let Some((_, step)) = block.id.door() {
        let other = position + step;
        if world_map
            .get_block(other)
            .is_some_and(|half| half.id.door().is_some())
        {
            world_map.remove_block(other);
        }
    }
}

/// The torches the block broken at `position` held fall with it: the one on top of it and those
/// on its sides, taken away and returned, with where they stood, to drop.
pub fn fall_held_blocks(world_map: &mut ChunkMap, position: IVec3) -> Vec<(IVec3, BlockData)> {
    let mut fallen = Vec::new();
    for step in [IVec3::Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        let next = position + step;
        let Some(held) = world_map.get_block(next).copied() else {
            continue;
        };
        if held.support(next) == Some(position) {
            world_map.remove_block(next);
            fallen.push((next, held));
        }
    }
    fallen
}

/// Opens or shuts the door, the trapdoor or the gate at `pos`, or switches the block of the
/// signal or of the power there, as a right click does. Returns whether one is there.
pub fn switch_block(world_map: &mut ChunkMap, pos: IVec3) -> bool {
    let Some(block) = world_map.get_block(pos).copied() else {
        return false;
    };
    if block.id.door().is_some() {
        // Both halves turn, and those of the other door of a double door with them
        let partner = double_door_partner(world_map, pos);
        for door in [Some(pos), partner].into_iter().flatten() {
            let step = world_map
                .get_block(door)
                .and_then(|half| half.id.door())
                .map(|(_, step)| step);
            for at in [Some(door), step.map(|step| door + step)]
                .into_iter()
                .flatten()
            {
                if let Some(turned) = world_map.get_block(at).and_then(BlockData::door_turned) {
                    world_map.set_block(at, turned);
                }
            }
        }
        return true;
    }
    // A door keeps the signal it last received (`signal::state::ON`)
    let toggled = block.id.toggled().map(|id| BlockData { id, ..block });
    let switched = toggled
        .or_else(|| use_signal_block(&block))
        .or_else(|| power::use_power_block(&block));
    if let Some(switched) = switched {
        world_map.set_block(pos, switched);
    }
    switched.is_some()
}

/// Uses the aimed block, if a right click with the held item changes it: a door, a bush of ripe
/// berries, a soil and a hoe, a tilled soil and a carrot or a potato planted on it, a cistern
/// and a bucket, a campfire and what it cooks or what lights it; or if it is a sign or a bedroll,
/// which the server acts upon. Returns whether it did.
fn use_block(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    dropped: &mut Vec<ItemStack>,
    signs: &mut Vec<IVec3>,
    bedrolls: &mut Vec<IVec3>,
    frames: &mut Vec<IVec3>,
    photo_frames: &mut Vec<IVec3>,
    displays: &mut Vec<IVec3>,
    fertilized: &mut Vec<IVec3>,
    used: &mut Vec<UsedBlock>,
) -> bool {
    if action.is_pressed(NetworkAction::SneakOrFlyDown) {
        return false;
    }
    let Ok(target) = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    }) else {
        return false;
    };
    let (pos, block) = (target.position, target.block);
    let become_block = |world_map: &mut ChunkMap, pos: IVec3, id: BlockId| {
        world_map.set_block(pos, BlockData::new(id, block.direction))
    };
    let slot = action.hotbar_slot;
    let held = held_item(player, action);
    let mut give = |player: &mut Player, item_id: ItemId, nb: u32| {
        let stack = ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        };
        let left = player.inventory.add_item_to_inventory(stack);
        if left > 0 {
            dropped.push(ItemStack { nb: left, ..stack });
        }
    };
    if switch_block(world_map, pos) {
        return true;
    }
    // A canvas shows the next of its size, both halves of one of two blocks
    if let Some((next, next_right)) = block
        .id
        .next_canvas()
        .filter(|_| player.game_mode.may_build())
    {
        let right = painting_right(block.direction);
        let is_right = matches!(
            block.id.decor_kind(),
            Some(DecorKind::Painting { right: true, .. })
        );
        let left = if is_right { pos - right } else { pos };
        become_block(world_map, left, next);
        if let Some(next_right) = next_right {
            become_block(world_map, left + right, next_right);
        }
        return true;
    }
    // A mod uses it, on the server: both sides change nothing here, the neutral prediction
    if block.id.behaviour() == Behaviour::Scripted {
        used.push(UsedBlock { pos, slot });
        return true;
    }
    // In adventure, the doors, the blocks of the signal and the blocks of the mods above, and
    // the chairs: nothing that writes, decorates, grows or fills
    if !player.game_mode.may_build() {
        return sitting::is_seat(block.id) && sitting::sit(player, pos, block.direction);
    }
    match (block.id, held) {
        (BlockId::Sign, _) => signs.push(pos),
        (id, _) if id.is_bedroll() => bedrolls.push(pos),
        // a respawn beacon sets the respawn point as a bed does (`server::world::home`)
        (BlockId::RespawnBeacon, _) => bedrolls.push(pos),
        (id, _) if sitting::is_seat(id) => {
            if !sitting::sit(player, pos, block.direction) {
                return false;
            }
        }
        (BlockId::FlowerPot | BlockId::ItemFrame, _) => displays.push(pos),
        (BlockId::MapFrame, _) => frames.push(pos),
        (BlockId::PhotoFrame, _) => photo_frames.push(pos),
        (BlockId::RipeBerryBush, _) => {
            become_block(world_map, pos, BlockId::BerryBush);
            give(player, ItemId::Berries, 2);
        }
        (BlockId::Dirt | BlockId::Grass | BlockId::Podzol | BlockId::Peat, Some(item))
            if item.tool().is_some_and(|tool| tool.kind == ToolKind::Hoe)
                && world_map.get_block(pos + IVec3::Y).is_none() =>
        {
            become_block(world_map, pos, BlockId::TilledSoil);
            player.wear_tool(slot, 1);
        }
        // A carrot or a potato is planted rather than eaten
        (BlockId::TilledSoil, Some(seed @ (ItemId::Carrot | ItemId::Potato)))
            if world_map.get_block(pos + IVec3::Y).is_none()
                && world_map.is_chunk_loaded(global_block_to_chunk_pos(&(pos + IVec3::Y))) =>
        {
            let ItemType::Block(sprout) = seed.get_default_type() else {
                return false;
            };
            player.inventory.remove_item_from_stack(slot, 1);
            world_map.set_block(
                pos + IVec3::Y,
                BlockData::new(sprout, BlockDirection::Front),
            );
        }
        // Compost grows a crop by a stage, ripens a bush, and may grow a sapling at once,
        // which only the server can (`fertilized`)
        (id, Some(ItemId::Compost))
            if next_stage(id).is_some() || id == BlockId::BerryBush || is_sapling(id) =>
        {
            player.inventory.remove_item_from_stack(slot, 1);
            if let Some(grown) = next_stage(id) {
                become_block(world_map, pos, grown);
            } else if id == BlockId::BerryBush {
                become_block(world_map, pos, BlockId::RipeBerryBush);
            } else {
                fertilized.push(pos);
            }
        }
        (BlockId::FullRainCistern, Some(ItemId::Bucket)) => {
            become_block(world_map, pos, BlockId::RainCistern);
            player.inventory.remove_item_from_stack(slot, 1);
            give(player, ItemId::WaterBucket, 1);
        }
        (BlockId::RainCistern, Some(ItemId::WaterBucket)) => {
            become_block(world_map, pos, BlockId::FullRainCistern);
            player.inventory.remove_item_from_stack(slot, 1);
            give(player, ItemId::Bucket, 1);
        }
        (BlockId::UnlitCampfire, Some(ItemId::Torch | ItemId::Flint | ItemId::FlintAndSteel)) => {
            become_block(world_map, pos, BlockId::Campfire);
        }
        // A flint and steel lights a TNT, which the server primes (`explosion::LIT_TNT`)
        (BlockId::Tnt, Some(ItemId::FlintAndSteel))
            if player.game_mode.may_build() && player.may_build_at(pos) =>
        {
            world_map.set_block(
                pos,
                BlockData {
                    level: crate::world::explosion::LIT_TNT,
                    ..block
                },
            );
            player.wear_tool(slot, 1);
        }
        // A campfire cooks at once what the furnace cooks into a food
        (BlockId::Campfire, Some(raw))
            if smelting_result(raw).is_some_and(|cooked| cooked.food_value().is_some()) =>
        {
            player.inventory.remove_item_from_stack(slot, 1);
            if let Some(roast) = smelting_result(raw) {
                give(player, roast, 1);
            }
        }
        _ => return false,
    }
    true
}

/// What a right click makes of a block of the signal: a lever pulled, a button pressed, a sensor
/// inverted, the next delay of a relay and the other mode of a gauge. `None` for any other.
fn use_signal_block(block: &BlockData) -> Option<BlockData> {
    let level = block.level;
    let (id, level) = match block.id.signal_kind()? {
        SignalKind::Lever => (block.id, level ^ state::ON),
        SignalKind::Button { .. } => (block.id, level | state::ON),
        SignalKind::LightSensor { inverted } => {
            let other = if inverted {
                BlockId::LightSensor
            } else {
                BlockId::InvertedLightSensor
            };
            (other, level)
        }
        SignalKind::Relay => {
            let delay = ((level & state::DELAY) + 1) & state::DELAY;
            (block.id, (level & !state::DELAY) | delay)
        }
        SignalKind::Gauge => (block.id, level ^ state::SUBTRACT),
        _ => return None,
    };
    Some(BlockData {
        id,
        level,
        ..*block
    })
}

/// Refuses a right click on a block that it uses, like a chest, unless the player sneaks.
fn refuse_used_block(
    world_map: &ChunkMap,
    target: &RaycastResponse,
    action: &PlayerFrameInput,
) -> Result<(), Refused> {
    match world_map.get_block(target.position) {
        Some(aimed)
            if aimed.id.is_usable() && !action.is_pressed(NetworkAction::SneakOrFlyDown) =>
        {
            // The client opens the block instead, and predicts no change either
            Err(Refused {
                reason: Refusal::UsesBlock(aimed.id),
                predicted_at: None,
            })
        }
        _ => Ok(()),
    }
}

/// The aimed block and the cell against its aimed face, where a block can be placed: empty or
/// replaceable, in a loaded chunk.
fn cell_against_aimed_face(
    player: &Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> Result<(RaycastResponse, IVec3), Refused> {
    let new_block_position = |target: &RaycastResponse| target.position + target.face.to_ivec3();
    let target = aimed_block(
        player,
        world_map,
        action,
        INTERACTION_DISTANCE,
        new_block_position,
    )?;
    refuse_used_block(world_map, &target, action)?;
    let position = new_block_position(&target);
    if !player.may_build_at(position) {
        return Err(Refused::at(position, Refusal::OutsideBuildZones));
    }

    if world_map
        .get_block(position)
        .is_some_and(|block| !block.id.is_replaceable())
    {
        return Err(Refused::at(position, Refusal::Occupied));
    }
    // A block is never placed into terrain that is not loaded, and must not use up the item
    // then. There is no block to re-state either: neither side has this chunk.
    if !world_map.is_chunk_loaded(global_block_to_chunk_pos(&position)) {
        return Err(Refused {
            reason: Refusal::ChunkNotLoaded,
            predicted_at: None,
        });
    }
    Ok((target, position))
}

/// Places the block held in the selected hotbar slot against the aimed face, and returns where
/// it placed it. A spawn egg makes its mob appear there instead, standing on the bottom of the
/// cell, and is returned.
fn place_block(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    slot: u32,
) -> Result<(Option<SpawnedMob>, Option<IVec3>), Refused> {
    let (target, position) = cell_against_aimed_face(player, world_map, action)?;
    let refused = |reason| Err(Refused::at(position, reason));
    if slot >= MAX_INVENTORY_SLOTS && slot != OFFHAND_SLOT {
        return refused(Refusal::InvalidSlot(slot));
    }
    let Some(&item) = player.inventory.inner.get(&slot) else {
        return refused(Refusal::EmptySlot(slot));
    };
    if let Some(kind) = item.item_id.spawned_mob() {
        // A minecart is put on the rail aimed at
        let cell = if kind.is_cart() {
            if !rails::is_rail(world_map.get_block(target.position)) {
                return refused(Refusal::NoSoil(BlockId::Rail));
            }
            target.position.as_vec3()
        } else {
            position.as_vec3()
        };
        player.inventory.remove_item_from_stack(slot, 1);
        let mob = SpawnedMob {
            kind,
            position: ServerMob::standing_at(kind, cell.x + 0.5, cell.y, cell.z + 0.5),
            size: item.item_id.spawned_size(),
        };
        return Ok((Some(mob), None));
    }
    let block_id = match item.item_type {
        ItemType::Block(block_id) => block_id,
        // a banner with patterns places its block all the same
        ItemType::Banner { .. } => match item.item_id.decor_block() {
            Some(block_id) => block_id,
            None => return refused(Refusal::NotABlock(item.item_type)),
        },
        _ => return refused(Refusal::NotABlock(item.item_type)),
    };
    // A block of the signal lies on a whole block, or a lever or a button on its side, or a
    // gravity crystal on any face of it
    let signal = block_id.signal_kind();
    let face = target.face.to_ivec3();
    let on_wall = signal.is_some_and(SignalKind::goes_on_walls) && face.y == 0;
    let on_any_face = signal.is_some_and(SignalKind::goes_on_any_face);
    if signal.is_some_and(SignalKind::needs_support) {
        let holder = if on_wall || on_any_face {
            target.position
        } else {
            position - IVec3::Y
        };
        if (face == IVec3::NEG_Y && !on_any_face) || !signal::holds(world_map.get_block(holder)) {
            return refused(Refusal::NoSoil(block_id));
        }
    }
    // A carpet lies on a block
    if block_id.decor_kind() == Some(DecorKind::Carpet)
        && !world_map
            .get_block(position - IVec3::Y)
            .is_some_and(|below| !below.id.is_replaceable())
    {
        return refused(Refusal::NoSoil(block_id));
    }

    if let Some(soils) = block_id.soil() {
        let below = world_map.get_block(position - IVec3::Y);
        if !below.is_some_and(|below| soils.contains(&below.id)) {
            return refused(Refusal::NoSoil(block_id));
        }
    }
    // A plant of the sea grows only in the water, a hanging vine only under a block
    let in_water = world_map
        .get_block(position)
        .is_some_and(|block| block.id == BlockId::Water);
    if block_id.is_submerged() && !in_water {
        return refused(Refusal::NoSoil(block_id));
    }
    if block_id.hangs()
        && !world_map
            .get_block(position + IVec3::Y)
            .is_some_and(|above| {
                above.id == block_id || matches!(above.get_hitbox(), BlockHitbox::FullBlock)
            })
    {
        return refused(Refusal::NoSoil(block_id));
    }
    // A door beside a door hinged on its left, facing the same way, is hinged on its right: the
    // two make a double door
    let hinged_right = block_id.door_top().is_some()
        && hinged_right_when_placed(world_map, position, facing(&action.camera));
    let hinge = if hinged_right { state::HINGE_RIGHT } else { 0 };
    // The top half of a door, above it
    let door_top = match block_id.door_top() {
        Some(top) => {
            let above = position + IVec3::Y;
            if world_map.get_block(above).is_some()
                || !world_map.is_chunk_loaded(global_block_to_chunk_pos(&above))
            {
                return refused(Refusal::Occupied);
            }
            let top = BlockData {
                level: hinge,
                ..BlockData::new(top, facing(&action.camera))
            };
            Some((above, top))
        }
        None => None,
    };
    // A lantern placed under a block hangs from it
    let hangs = (block_id == BlockId::Lantern || block_id.hanging_lantern().is_some())
        && target.face.to_ivec3() == IVec3::NEG_Y;
    let block_id = if hangs {
        block_id
            .hanging_lantern()
            .unwrap_or(BlockId::HangingLantern)
    } else {
        block_id
    };

    // A torch placed against the side of a block leans on it; else it stands on the block below
    let block_id = if block_id == BlockId::Torch {
        let holds = |cell| {
            world_map
                .get_block(cell)
                .is_some_and(|block| matches!(block.get_hitbox(), BlockHitbox::FullBlock))
        };
        if BlockDirection::toward(-target.face.to_ivec3()).is_some() && holds(target.position) {
            BlockId::WallTorch
        } else if holds(position - IVec3::Y) {
            BlockId::Torch
        } else {
            return refused(Refusal::NoSoil(block_id));
        }
    } else {
        block_id
    };

    let (direction, level) = match placement(block_id, face, action.camera.forward().into(), hinge)
    {
        Ok(placement) => placement,
        Err(reason) => return refused(reason),
    };
    // Refused only where what the player would bump into overlaps it: a block under its feet
    // while it jumps, or one it walks through, as a torch, is placed
    let placed = BlockData {
        level,
        ..BlockData::new(block_id, direction)
    };
    let overlaps = block_overlaps_player(&placed, position, player)
        || door_top.is_some_and(|(above, top)| block_overlaps_player(&top, above, player));
    if overlaps {
        return refused(Refusal::InsidePlayer);
    }
    // A canvas of two blocks takes the cell on its right too
    if let Some((right_half, step)) = block_id.other_painting_half(direction) {
        let right = position + step;
        let right_block = BlockData::new(right_half, direction);
        let free = world_map
            .get_block(right)
            .is_none_or(|block| block.id.is_replaceable());
        if !free
            || !world_map.is_chunk_loaded(global_block_to_chunk_pos(&right))
            || block_overlaps_player(&right_block, right, player)
        {
            return refused(Refusal::Occupied);
        }
        world_map.set_block(right, right_block);
    }
    // A bed takes the cell beyond its foot, away from the player, for its head
    if block_id.is_bedroll() {
        let head = position + bed_head_step(direction);
        let head_block = BlockData {
            level: BED_HEAD,
            ..BlockData::new(block_id, direction)
        };
        let free = world_map
            .get_block(head)
            .is_none_or(|block| block.id.is_replaceable());
        if !free
            || !world_map.is_chunk_loaded(global_block_to_chunk_pos(&head))
            || block_overlaps_player(&head_block, head, player)
        {
            return refused(Refusal::Occupied);
        }
        world_map.set_block(head, head_block);
    }
    if let Some((above, top)) = door_top {
        world_map.set_block(above, top);
    }

    player.inventory.remove_item_from_stack(slot, 1);
    world_map.set_block(position, placed);
    // A rail joins the rails beside it, and takes its shape from them
    if signal.is_some_and(SignalKind::is_rail) {
        let look = action.camera.forward();
        let along = if look.x.abs() > look.z.abs() {
            IVec3::X
        } else {
            IVec3::Z
        };
        rails::place_rail(world_map, position, block_id, along);
    }
    if block_id.is_container() {
        world_map.insert_container(position, Container::default());
    }
    // A chest beside a chest alone joins it: the two are a large chest
    if block_id == BlockId::Chest {
        join_placed_chest(world_map, position);
    }
    if block_id.holds_furnace() {
        world_map.insert_furnace(position, Furnace::default());
    }
    if block_id.holds_power_cell() {
        world_map.insert_power_cell(position, PowerCell::default());
    }
    Ok((None, Some(position)))
}

/// Chews the food held in the selected hotbar slot for the time of `action`: whether it is now
/// eaten, after `EAT_MS` of the button held on it, as in Minecraft. A player who could not eat it
/// is refused at once, without chewing.
fn chew(player: &mut Player, action: &PlayerFrameInput) -> Result<bool, Refused> {
    may_eat(player, action)?;
    if player.eat_slot != action.hotbar_slot {
        player.eat_slot = action.hotbar_slot;
        player.eat_ms = 0;
    }
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32;
    player.eat_ms = (player.eat_ms + delta).min(EAT_MS);
    if player.eat_ms < EAT_MS {
        return Ok(false);
    }
    player.eat_ms = 0;
    Ok(true)
}

/// Whether the player may eat the food held in the selected hotbar slot: not when it has all
/// its food, so that no food is lost, unless the food heals.
fn may_eat(player: &Player, action: &PlayerFrameInput) -> Result<ItemId, Refused> {
    let slot = action.hotbar_slot;
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    let item = held_item(player, action)
        .filter(|item| item.food_value().is_some())
        .ok_or(refused(Refusal::EmptySlot(slot)))?;
    // A healing food is eaten for its effect, even by a player who has all its food
    if player.food >= MAX_FOOD && item.food_effect().is_none() {
        return Err(refused(Refusal::NotHungry));
    }
    Ok(item)
}

/// Eats one of the food held in the selected hotbar slot, which gives food and saturation. It is
/// refused to a player who has all its food, so that no food is lost.
fn eat(player: &mut Player, action: &PlayerFrameInput) -> Result<(), Refused> {
    let slot = action.hotbar_slot;
    let item = may_eat(player, action)?;
    let (food, saturation) = item.food_value().expect("may_eat holds a food");
    player.inventory.remove_item_from_stack(slot, 1);
    player.eat(food, saturation);
    if let Some((kind, level, ticks)) = item.food_effect() {
        player.effects.give(kind, level, ticks);
    }
    // The bowl of a soup is left in the hand
    if let Some(remains) = item.eaten_remains() {
        let bowl = ItemStack {
            item_id: remains,
            item_type: remains.get_default_type(),
            nb: 1,
        };
        if player.inventory.inner.contains_key(&slot) {
            player.inventory.add_item_to_inventory(bowl);
        } else {
            player.inventory.inner.insert(slot, bowl);
        }
    }
    Ok(())
}

/// Drinks the bucket of milk held in the selected hotbar slot, which takes every status effect
/// away and leaves the empty bucket in its place. It is refused to a player under none, so that
/// no milk is lost.
fn drink_milk(player: &mut Player, action: &PlayerFrameInput) -> Result<(), Refused> {
    let slot = action.hotbar_slot;
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    if held_item(player, action) != Some(ItemId::MilkBucket) {
        return Err(refused(Refusal::EmptySlot(slot)));
    }
    if player.effects.is_empty() {
        return Err(refused(Refusal::NotHungry));
    }
    player.effects.clear();
    player.slowness = 0;
    player.swiftness = 0;
    player.jump_boost = 0;
    player.inventory.inner.insert(
        slot,
        ItemStack {
            item_id: ItemId::Bucket,
            item_type: ItemId::Bucket.get_default_type(),
            nb: 1,
        },
    );
    Ok(())
}

/// Drinks the potion held in the selected hotbar slot, which gives its effect
/// (`alchemy::potion_effect`), and leaves the empty vial in its place.
fn drink_potion(player: &mut Player, action: &PlayerFrameInput) -> Result<(), Refused> {
    let slot = action.hotbar_slot;
    let refused = |reason| Refused {
        reason,
        predicted_at: None,
    };
    let stack = *player
        .inventory
        .inner
        .get(&slot)
        .ok_or(refused(Refusal::EmptySlot(slot)))?;
    let (kind, level, ticks) =
        crate::world::alchemy::potion_effect(&stack).ok_or(refused(Refusal::EmptySlot(slot)))?;
    player.take_effect(kind, level, ticks);
    player.inventory.remove_item_from_stack(slot, 1);
    let vial = ItemStack {
        item_id: ItemId::GlassVial,
        item_type: ItemId::GlassVial.get_default_type(),
        nb: 1,
    };
    if player.inventory.inner.contains_key(&slot) {
        player.inventory.add_item_to_inventory(vial);
    } else {
        player.inventory.inner.insert(slot, vial);
    }
    Ok(())
}

/// Fills a glass vial of the stack held in the selected hotbar slot at the source of water the
/// player aims at, which stays. A single vial becomes the water vial; from a stack, the water
/// vial goes into the inventory, and is returned when there is no room for it.
fn fill_vial(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
) -> Result<Option<ItemStack>, Refused> {
    let target = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })?;
    refuse_used_block(world_map, &target, action)?;
    if target.block.id != BlockId::Water || !is_source(&target.block) {
        return Err(Refused {
            reason: Refusal::NotASource(target.block.id),
            predicted_at: None,
        });
    }
    let water = ItemStack {
        item_id: ItemId::WaterVial,
        item_type: ItemId::WaterVial.get_default_type(),
        nb: 1,
    };
    let slot = action.hotbar_slot;
    if player
        .inventory
        .inner
        .get(&slot)
        .is_some_and(|held| held.nb == 1)
    {
        player.inventory.inner.insert(slot, water);
        return Ok(None);
    }
    player.inventory.remove_item_from_stack(slot, 1);
    let left = player.inventory.add_item_to_inventory(water);
    Ok((left > 0).then_some(water))
}

/// Fills the bucket held in the selected hotbar slot from the source the player aims at, water
/// or lava, which is taken away. A single bucket becomes the full bucket; from a stack, the
/// full bucket goes into the inventory, and is returned when there is no room for it.
fn fill_bucket(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
) -> Result<Option<ItemStack>, Refused> {
    let target = aimed_block(player, world_map, action, INTERACTION_DISTANCE, |target| {
        target.position
    })?;
    refuse_used_block(world_map, &target, action)?;
    if !player.may_build_at(target.position) {
        return Err(Refused::at(target.position, Refusal::OutsideBuildZones));
    }
    if !is_source(&target.block) {
        return Err(Refused::at(
            target.position,
            Refusal::NotASource(target.block.id),
        ));
    }

    let full = if target.block.id == BlockId::Lava {
        ItemId::LavaBucket
    } else {
        ItemId::WaterBucket
    };
    world_map.remove_block(target.position);
    let water_bucket = ItemStack {
        item_id: full,
        item_type: full.get_default_type(),
        nb: 1,
    };
    let slot = action.hotbar_slot;
    if player
        .inventory
        .inner
        .get(&slot)
        .is_some_and(|held| held.nb == 1)
    {
        player.inventory.inner.insert(slot, water_bucket);
        return Ok(None);
    }
    player.inventory.remove_item_from_stack(slot, 1);
    let left = player.inventory.add_item_to_inventory(water_bucket);
    Ok((left > 0).then_some(water_bucket))
}

/// Pours the `liquid` of the full bucket held in the selected hotbar slot against the aimed
/// face, where a block would be placed: a source, which the flow of the server then spreads.
/// The full bucket becomes a bucket. A liquid stops nobody, so it may be poured where the
/// player stands; into a source, it would change nothing, and the full bucket is kept.
fn pour_liquid(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    liquid: Liquid,
) -> Result<(), Refused> {
    let (_, position) = cell_against_aimed_face(player, world_map, action)?;
    if world_map.get_block(position).is_some_and(is_source) {
        return Err(Refused::at(position, Refusal::Occupied));
    }

    world_map.set_block(position, liquid.at(0));
    player.inventory.inner.insert(
        action.hotbar_slot,
        ItemStack {
            item_id: ItemId::Bucket,
            item_type: ItemId::Bucket.get_default_type(),
            nb: 1,
        },
    );
    Ok(())
}

/// Lights a fire with the flint and steel held in the selected hotbar slot, in the air cell
/// against the aimed face, where a fire stays (`fire_can_stay`). The flint and steel wears by
/// one. A fire stops nobody: it may be lit where the player stands.
fn light_fire(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
) -> Result<(), Refused> {
    let (_, position) = cell_against_aimed_face(player, world_map, action)?;
    if world_map.get_block(position).is_some() {
        return Err(Refused::at(position, Refusal::Occupied));
    }
    if !fire_can_stay(world_map, position) {
        return Err(Refused::at(position, Refusal::FireWouldNotStay));
    }
    world_map.set_block(
        position,
        BlockData::new(BlockId::Fire, BlockDirection::Front),
    );
    player.wear_tool(action.hotbar_slot, 1);
    Ok(())
}

/// How a hand places `block_id` against the face `face` of the block it aims at, looking along
/// `look`: where the block is turned and the state of its `level` that says it (on a wall, up
/// or down, a part's facing), `hinge` for a door. The one rule of the turns of the blocks, which
/// `place_block` and the blocks laid at a distance (`placed_from`) follow.
fn placement(
    block_id: BlockId,
    face: IVec3,
    look: Vec3,
    hinge: u8,
) -> Result<(BlockDirection, u8), Refusal> {
    let signal = block_id.signal_kind();
    let on_wall = signal.is_some_and(SignalKind::goes_on_walls) && face.y == 0;
    let on_any_face = signal.is_some_and(SignalKind::goes_on_any_face);
    // A part of a vehicle faces the way it is placed (`vehicles::parts::placed`)
    let part = PartKind::of(block_id).map(|kind| crate::vehicles::parts::placed(kind, face, look));
    // A vine is turned toward the block it is placed against, a furnace or a chest toward the
    // player
    let direction = match block_id {
        _ if part.is_some() => part.map_or(BlockDirection::Front, |(direction, _)| direction),
        BlockId::Vine | BlockId::Ladder | BlockId::WallTorch => {
            let Some(toward) = BlockDirection::toward(-face) else {
                return Err(Refusal::NotASide);
            };
            toward
        }
        BlockId::Furnace
        | BlockId::Still
        | BlockId::Chest
        | BlockId::Door
        | BlockId::Bedroll
        | BlockId::Sign
        | BlockId::MapFrame
        | BlockId::PhotoFrame => facing_look(look),
        id if id.form().is_some_and(Form::faces_placer) => facing_look(look),
        // A frame, a canvas or a banner hangs on the wall it is placed against
        id if id.decor_kind().is_some_and(DecorKind::on_wall) => {
            let Some(toward) = BlockDirection::toward(-face) else {
                return Err(Refusal::NotASide);
            };
            toward
        }
        id if id.decor_kind().is_some_and(DecorKind::faces_placer) => facing_look(look),
        id if id.power().is_some_and(PowerKind::faces_placer) => facing_look(look),
        // A lever or a button on a wall is turned toward it
        _ if on_wall => match BlockDirection::toward(-face) {
            Some(toward) => toward,
            None => return Err(Refusal::NotASide),
        },
        // A funnel placed against the side of a block passes its items on into it
        BlockId::Funnel => BlockDirection::toward(-face).unwrap_or(BlockDirection::Front),
        // A gravity crystal faces the block holding it
        _ if on_any_face => BlockDirection::toward(-face).unwrap_or(BlockDirection::Front),
        // A relay, an inverter or a gauge gives its power away from the player, a conveyor
        // carries away from it
        BlockId::Conveyor => signal::opposite(facing_look(look)),
        // A harvester faces the player, as an ejector
        BlockId::Harvester => facing_look(look),
        _ if signal.is_some_and(SignalKind::is_diode) => signal::opposite(facing_look(look)),
        // A ram or an ejector faces the player, up or down too
        _ if signal.is_some_and(SignalKind::faces_six_ways) => facing_look(look),
        _ => BlockDirection::Front,
    };
    let level = if let Some((_, level)) = part {
        level
    } else if on_wall {
        state::ON_WALL
    } else if on_any_face {
        match face.y {
            1 => state::DOWN,
            -1 => state::UP,
            _ => 0,
        }
    } else if block_id == BlockId::Funnel {
        // down, unless placed against a side
        if face.y == 0 {
            0
        } else {
            state::DOWN
        }
    } else if signal.is_some_and(SignalKind::faces_six_ways) {
        if look.y < -0.7 {
            state::UP
        } else if look.y > 0.7 {
            state::DOWN
        } else {
            0
        }
    } else {
        hinge
    };
    Ok((direction, level))
}

/// `block_id` as a player standing on the side `side` of its cell (a horizontal step) places it,
/// looking at it, against the block beyond: a chest's lock, a furnace's mouth, the seat of a
/// chair, the low step of a stair, the foot of a bed and a door's front toward `side`; a ladder,
/// a wall torch, a painting or a lever on the wall on the other side; a conveyor carrying away
/// from `side`. None for a step that is not horizontal, or a block that cannot be placed so.
pub fn placed_from(block_id: BlockId, side: IVec3) -> Option<BlockData> {
    BlockDirection::toward(side)?;
    let (direction, level) = placement(block_id, side, -side.as_vec3(), 0).ok()?;
    Some(BlockData {
        level,
        ..BlockData::new(block_id, direction)
    })
}

/// The horizontal side of its cell a player stood on to place `block` turned as it is
/// (`placed_from`), north first; None for a block that every side places alike, as stone.
pub fn side_placed_from(block: &BlockData) -> Option<IVec3> {
    let sides = [IVec3::NEG_Z, IVec3::Z, IVec3::X, IVec3::NEG_X];
    let placed = sides.map(|side| placed_from(block.id, side).map(|placed| placed.direction));
    if placed.iter().all(|direction| *direction == placed[0]) {
        return None;
    }
    sides
        .into_iter()
        .zip(placed)
        .find(|(_, direction)| *direction == Some(block.direction))
        .map(|(side, _)| side)
}

/// The direction that turns the front of a block toward a player looking through `camera`:
/// against the horizontal axis it looks the most along.
fn facing(camera: &Transform) -> BlockDirection {
    facing_look(camera.forward().into())
}

/// The direction that turns the front of a block toward a player looking along `look`.
fn facing_look(look: Vec3) -> BlockDirection {
    let step = if look.x.abs() > look.z.abs() {
        IVec3::new(-look.x.signum() as i32, 0, 0)
    } else {
        IVec3::new(0, 0, -look.z.signum() as i32)
    };
    BlockDirection::toward(step).unwrap_or(BlockDirection::Front)
}

/// How far a box must reach into the player's to overlap it: a block that only touches the
/// player, as the one under its feet, leaves it room.
const OVERLAP_MARGIN: f32 = 1e-4;

/// Whether `block` placed at `block_position` would overlap the player's box, whose `position`
/// is its centre: by its collision boxes, what the player would bump into, not its cell. A block
/// the player walks through, as a torch, a flower or a rail, never does.
fn block_overlaps_player(block: &BlockData, block_position: IVec3, player: &Player) -> bool {
    let half = player.half_size();
    let (low, high) = (player.position - half, player.position + half);
    let cell = block_position.as_vec3();
    let boxes = match block.get_hitbox() {
        BlockHitbox::None => None,
        BlockHitbox::FullBlock => Some((Vec3::ZERO, Vec3::splat(CUBE_SIZE))),
        BlockHitbox::Aabb(hitbox) => Some((hitbox.min.into(), hitbox.max.into())),
    };
    let second = block
        .get_second_hitbox()
        .map(|hitbox| (Vec3::from(hitbox.min), Vec3::from(hitbox.max)));
    boxes.into_iter().chain(second).any(|(min, max)| {
        let (min, max) = (cell + min, cell + max);
        (min.cmplt(high - OVERLAP_MARGIN) & max.cmpgt(low + OVERLAP_MARGIN)).all()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::game_mode::GameMode;
    use crate::players::hands::HandUses;
    use crate::world::FaceDirection;
    use crate::world::{BlockId, Furnace, ItemId, ItemStack, PortalColor};
    use bevy::math::IVec3;
    use bevy::prelude::Transform;

    const TARGET: IVec3 = IVec3::new(0, 0, -3);

    /// The hits a bare hand breaks `id` in.
    fn hand_hits(id: BlockId) -> u32 {
        id.break_hits(None, 1).unwrap()
    }

    /// A player at the centre of block (0,0,0), looking down -Z at `TARGET`, left-clicking.
    fn left_click_on(id: BlockId) -> (Player, ChunkMap, PlayerFrameInput) {
        let position = Vec3::splat(0.5);
        let camera = Transform::from_translation(position);
        let player = Player::new(1, "tester".to_string(), position, camera);
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(TARGET, TARGET, id);
        world.take_changed_blocks();
        let input = PlayerFrameInput {
            delta_ms: HIT_MS,
            inputs: [NetworkAction::LeftClick].into(),
            camera,
            ..Default::default()
        };
        (player, world, input)
    }

    #[test]
    fn breaking_takes_the_same_time_at_any_frame_rate() {
        let break_ms = u64::from(hand_hits(BlockId::Stone)) * HIT_MS;
        for delta_ms in [4, 7, 16, 33, 100] {
            let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
            input.delta_ms = delta_ms;
            let mut held_ms = 0;
            while world.get_block(TARGET).is_some() {
                assert!(
                    held_ms < break_ms,
                    "{delta_ms} ms: not broken after {held_ms} ms"
                );
                simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &input,
                    CallerType::Server,
                );
                held_ms += delta_ms;
            }
            assert!(
                held_ms >= break_ms,
                "{delta_ms} ms: broken after {held_ms} ms"
            );
        }
    }

    #[test]
    fn releasing_the_button_drops_the_time_held() {
        let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
        input.delta_ms = HIT_MS - 1;
        let mut released = input.clone();
        released.inputs.clear();
        for input in [&input, &released, &input] {
            simulate_player_block_interactions(&mut player, &mut world, input, CallerType::Server);
        }
        assert_eq!(world.cracks().progress(TARGET), 0);
    }

    #[test]
    fn hits_left_over_by_a_broken_block_do_not_reach_the_one_behind() {
        let (mut player, mut world, mut input) = left_click_on(BlockId::Dandelion);
        let behind = TARGET + IVec3::NEG_Z;
        world.fill_box(behind, behind, BlockId::Stone);
        assert_eq!(hand_hits(BlockId::Dandelion), 1);
        // Two hits in one long frame: the second one has no block left to hit
        input.delta_ms = 2 * HIT_MS;
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert!(world.get_block(TARGET).is_none());
        assert_eq!(world.cracks().progress(behind), 0);
    }

    #[test]
    fn breaking_a_regular_block_takes_its_break_time() {
        let (mut player, mut world, input) = left_click_on(BlockId::Dirt);
        let steps = hand_hits(BlockId::Dirt);
        for _ in 1..steps {
            let done = simulate_player_block_interactions(
                &mut player,
                &mut world,
                &input,
                CallerType::Server,
            );
            assert!(done.broken.is_empty());
            assert!(world.get_block(TARGET).is_some());
        }
        let broken =
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server)
                .broken;
        assert!(world.get_block(TARGET).is_none());
        assert_eq!(world.take_changed_blocks(), vec![TARGET]);
        assert_eq!(
            broken,
            vec![BrokenBlock {
                position: TARGET,
                block: BlockId::Dirt,
                contents: None,
                furnace: None,
                harvested: true,
            }]
        );
        // The items are dropped by the server, not given to the player
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn each_hit_cracks_the_block_by_its_miner_and_changes_no_block() {
        let (mut player, mut world, input) = left_click_on(BlockId::Stone);
        let hits = hand_hits(BlockId::Stone);
        assert!(hits > 2);
        let mut before = 0;
        for done in 1..=2 {
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
            // The part of the break done, out of `BREAK_PROGRESS_FULL`, in the overlay
            let expected = (u32::from(BREAK_PROGRESS_FULL) * done / hits) as u8;
            assert_eq!(
                world.crack(TARGET),
                Some(crate::world::Crack {
                    progress: expected,
                    miner: Some(player.id),
                })
            );
            let changed: Vec<(IVec3, u8)> = world
                .take_changed_cracks()
                .into_iter()
                .map(|(at, was)| (at, was.map_or(0, |crack| crack.progress)))
                .collect();
            assert_eq!(changed, vec![(TARGET, before)]);
            assert!(world.take_changed_blocks().is_empty(), "no block update");
            assert_eq!(world.get_block(TARGET).unwrap().breaking_progress, 0);
            before = expected;
        }
        // Broken, it takes its crack with it
        for _ in 3..=hits {
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        }
        assert!(world.get_block(TARGET).is_none());
        assert_eq!(world.crack(TARGET), None);
        assert_eq!(world.take_changed_blocks(), vec![TARGET]);
    }

    #[test]
    fn the_server_restates_the_cell_the_client_predicted_an_edit_in() {
        let (mut player, mut world, mut input) = left_click_on(BlockId::Bedrock);
        let elsewhere = TARGET + IVec3::Y * 3;
        input.predicted_block = Some(elsewhere);
        world.fill_box(elsewhere, elsewhere, BlockId::Dirt);
        world.take_changed_blocks();
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        let restated = world.take_changed_blocks();
        assert!(restated.contains(&elsewhere), "{restated:?}");
        // and even with nothing aimed at, released, or asleep
        input.inputs.clear();
        player.sleeping = Some(crate::players::sleeping::Rest {
            foot: TARGET,
            head: TARGET,
            direction: BlockDirection::Front,
            slept_ms: 0,
        });
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(world.take_changed_blocks(), vec![elsewhere]);
        // a client restates nothing
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Client);
        assert!(world.take_changed_blocks().is_empty());
    }

    #[test]
    fn mining_bedrock_changes_nothing_and_the_server_restates_it() {
        let (mut player, mut world, input) = left_click_on(BlockId::Bedrock);
        for _ in 0..1000 {
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        }
        assert_eq!(world.get_block(TARGET).unwrap().id, BlockId::Bedrock);
        assert_eq!(world.cracks().progress(TARGET), 0);
        // the server re-states the block to the clients that may have predicted otherwise
        assert_eq!(world.take_changed_blocks(), vec![TARGET]);
    }

    #[test]
    fn a_client_refusing_an_interaction_reports_nothing() {
        let (mut player, mut world, input) = left_click_on(BlockId::Bedrock);
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Client);
        assert!(world.take_changed_blocks().is_empty());
    }

    #[test]
    fn breaking_a_block_that_is_too_far_reports_it() {
        let (mut player, mut world, input) = left_click_on(BlockId::Stone);
        let far = IVec3::new(0, 0, -8);
        world.fill_box(far, far, BlockId::Stone);
        world.take_changed_blocks();
        world.remove_block(TARGET);
        world.take_changed_blocks();

        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        assert_eq!(world.cracks().progress(far), 0);
        assert_eq!(world.take_changed_blocks(), vec![far]);
    }

    /// A player two blocks behind `TARGET`'s neighbour, holding dirt, right-clicking the face of
    /// a block at z = -1 that looks toward block (0,0,0): the new block goes in the next chunk.
    fn place_across_a_chunk_border(world: &mut ChunkMap) -> Player {
        place_across_a_chunk_border_holding(world, ItemId::Dirt)
    }

    /// `place_across_a_chunk_border`, holding `item` in place of the dirt.
    fn place_across_a_chunk_border_holding(world: &mut ChunkMap, item: ItemId) -> Player {
        let position = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(position);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, world, &input, CallerType::Server);
        player
    }

    #[test]
    fn right_click_on_a_table_a_chest_or_a_furnace_places_nothing_unless_sneaking() {
        let cases = [false, true].into_iter().flat_map(|sneaking| {
            let placed = sneaking.then_some(BlockId::Dirt);
            [
                BlockId::CraftingTable,
                BlockId::Chest,
                BlockId::Furnace,
                BlockId::LitFurnace,
            ]
            .map(|used| (used, sneaking, placed))
        });
        for (used, sneaking, placed) in cases {
            let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
            let position = Vec3::new(0.5, 0.5, 2.5);
            let camera = Transform::from_translation(position);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.inventory.inner.insert(
                0,
                ItemStack {
                    item_id: ItemId::Dirt,
                    item_type: ItemId::Dirt.get_default_type(),
                    nb: 1,
                },
            );
            world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), used);
            let mut input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                ..Default::default()
            };
            if sneaking {
                input.inputs.insert(NetworkAction::SneakOrFlyDown);
            }

            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

            assert_eq!(
                world.get_block(IVec3::ZERO).map(|b| b.id),
                placed,
                "{used:?}, sneaking: {sneaking}"
            );
        }
    }

    #[test]
    fn holding_the_right_button_places_a_block_once_per_repeat_time() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        let mut player = place_across_a_chunk_border(&mut world);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::Dirt,
                item_type: ItemId::Dirt.get_default_type(),
                nb: 2,
            },
        );
        let camera = Transform::from_translation(player.position);
        let mut input = PlayerFrameInput {
            delta_ms: 16,
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        let mut released = input.clone();
        released.inputs.clear();
        let hold = |player: &mut Player, world: &mut ChunkMap, input: &PlayerFrameInput| {
            simulate_player_block_interactions(player, world, input, CallerType::Server)
        };
        let next = IVec3::new(0, 0, 1);

        // The first block was placed at once; the next one waits while the button is held
        let mut held_ms = 0;
        while world.get_block(next).is_none() {
            assert!(held_ms <= PLACE_REPEAT_MS, "not placed after {held_ms} ms");
            hold(&mut player, &mut world, &input);
            held_ms += input.delta_ms;
        }
        assert!(held_ms >= PLACE_REPEAT_MS, "placed after {held_ms} ms");

        // Released and pressed again, a block is placed at once
        world.remove_block(next);
        hold(&mut player, &mut world, &released);
        input.delta_ms = 1;
        hold(&mut player, &mut world, &input);
        assert_eq!(world.get_block(next).map(|b| b.id), Some(BlockId::Dirt));
    }

    #[test]
    fn placing_a_block_across_a_chunk_border_uses_the_item() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        let player = place_across_a_chunk_border(&mut world);
        assert_eq!(
            world.get_block(IVec3::ZERO).map(|b| b.id),
            Some(BlockId::Dirt)
        );
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn placing_where_the_player_stands_reports_the_refused_position() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        // the player's feet are inside the cell the block would take
        let position = Vec3::new(0.5, 0.5, 0.5);
        let camera = Transform::from_translation(position + Vec3::new(0.0, 0.0, 2.0))
            .looking_at(Vec3::new(0.5, 0.5, -0.5), Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::Dirt,
                item_type: ItemId::Dirt.get_default_type(),
                nb: 1,
            },
        );
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        world.take_changed_blocks();
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };

        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        assert_eq!(world.get_block(IVec3::ZERO), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
        assert_eq!(world.take_changed_blocks(), vec![IVec3::ZERO]);
    }

    #[test]
    fn placing_a_block_into_an_unloaded_chunk_keeps_the_item() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1));
        let player = place_across_a_chunk_border(&mut world);
        assert_eq!(world.get_block(IVec3::ZERO), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn a_block_placed_into_water_replaces_it() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        world.fill_box(IVec3::ZERO, IVec3::ZERO, BlockId::Water);
        let player = place_across_a_chunk_border(&mut world);
        assert_eq!(
            world.get_block(IVec3::ZERO).map(|b| b.id),
            Some(BlockId::Dirt)
        );
        assert!(player.inventory.inner.is_empty());
    }

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    /// Hits the chest at `TARGET` until it breaks, and returns what breaking it gave.
    fn break_chest(
        player: &mut Player,
        world: &mut ChunkMap,
        input: &PlayerFrameInput,
    ) -> Vec<BrokenBlock> {
        let steps = hand_hits(BlockId::Chest);
        (0..steps)
            .flat_map(|_| {
                simulate_player_block_interactions(player, world, input, CallerType::Server).broken
            })
            .collect()
    }

    /// Two chests placed side by side on a floor, by a right click on the floor as a player
    /// does, are one large chest of 54 slots from either half, and breaking a half drops what
    /// it held only (#208).
    #[test]
    fn two_chests_placed_side_by_side_are_one_large_chest_until_a_half_breaks() {
        use crate::players::inventory::{
            opened_containers, simulate_inventory_actions, InventoryAction, SECOND_HALF_START,
        };
        use crate::world::large_chest;

        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(IVec3::new(-4, 0, -4), IVec3::new(4, 0, 4), BlockId::Stone);
        let eye = Vec3::new(0.5, 2.6, 2.5);
        let feet = Vec3::new(0.5, 1.0 + crate::players::PLAYER_HEIGHT / 2.0, 2.5);
        let mut player = Player::new(
            1,
            "tester".to_string(),
            feet,
            Transform::from_translation(eye),
        );
        player.inventory.inner.insert(0, stack(ItemId::Chest, 4));
        let click = |player: &mut Player, world: &mut ChunkMap, button, at: Vec3| {
            let input = PlayerFrameInput {
                delta_ms: HIT_MS,
                inputs: [button].into(),
                camera: Transform::from_translation(eye).looking_at(at, Vec3::Y),
                ..Default::default()
            };
            player.place_wait_ms = 0;
            simulate_player_block_interactions(player, world, &input, CallerType::Server)
        };
        // right clicks on the top of the floor, at x = 0 then 1, -1 and 2
        let place = |player: &mut Player, world: &mut ChunkMap, x: i32| {
            let floor_top = Vec3::new(x as f32 + 0.5, 1.0, -0.5);
            click(player, world, NetworkAction::RightClick, floor_top);
            IVec3::new(x, 1, -1)
        };
        let first = place(&mut player, &mut world, 0);
        let second = place(&mut player, &mut world, 1);
        assert_eq!(world.get_block(second).map(|b| b.id), Some(BlockId::Chest));
        assert_eq!(large_chest(&world, first), Some((first, second)));
        assert_eq!(large_chest(&world, second), Some((first, second)));
        // drawn as one: each half knows the side of the other
        assert_eq!(
            crate::world::joined_side(world.get_block(first).unwrap()),
            Some(IVec3::X)
        );
        // a third chest on either end stays a chest alone
        for x in [-1, 2] {
            let third = place(&mut player, &mut world, x);
            assert_eq!(world.get_block(third).map(|b| b.id), Some(BlockId::Chest));
            assert_eq!(large_chest(&world, third), None);
            world.remove_block(third);
        }
        assert_eq!(large_chest(&world, first), Some((first, second)));

        let mut contents = Container::default();
        contents.slots[0] = Some(stack(ItemId::Stone, 10));
        world.insert_container(first, contents.clone());
        let mut other = Container::default();
        other.slots[0] = Some(stack(ItemId::Dirt, 5));
        world.insert_container(second, other.clone());
        // opened from either half, the 54 slots of both, the first half first
        for opened_at in [second, first] {
            let input = PlayerFrameInput {
                inventory_actions: vec![InventoryAction::OpenChest(opened_at)],
                ..Default::default()
            };
            simulate_inventory_actions(&mut player, &mut world, &input, CallerType::Server);
            assert_eq!(player.inventory.open_chest, Some(opened_at));
            let opened = opened_containers(&world, opened_at).unwrap();
            assert_eq!(
                opened,
                vec![(first, contents.clone()), (second, other.clone())]
            );
        }
        let input = PlayerFrameInput {
            inventory_actions: vec![InventoryAction::LeftClickSlot(SECOND_HALF_START)],
            ..Default::default()
        };
        simulate_inventory_actions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(player.inventory.floating, Some(stack(ItemId::Dirt, 5)));
        let input = PlayerFrameInput {
            inventory_actions: vec![InventoryAction::LeftClickSlot(SECOND_HALF_START + 1)],
            ..Default::default()
        };
        simulate_inventory_actions(&mut player, &mut world, &input, CallerType::Server);
        let mut other = Container::default();
        other.slots[1] = Some(stack(ItemId::Dirt, 5));
        assert_eq!(world.container(second), Some(&other));

        // the second half broken drops what it held, the first keeps its own, alone again
        let front_of_second = Vec3::new(1.5, 1.5, 0.0);
        let broken: Vec<BrokenBlock> = (0..hand_hits(BlockId::Chest) * 2)
            .flat_map(|_| {
                click(
                    &mut player,
                    &mut world,
                    NetworkAction::LeftClick,
                    front_of_second,
                )
                .broken
            })
            .collect();
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].position, second);
        assert_eq!(broken[0].contents, Some(other));
        assert_eq!(world.get_block(second), None);
        assert_eq!(world.get_block(first).map(|b| b.level), Some(0));
        assert_eq!(large_chest(&world, first), None);
        assert_eq!(
            opened_containers(&world, first).unwrap(),
            vec![(first, contents)]
        );
    }

    #[test]
    fn placing_a_chest_gives_it_empty_contents() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        let position = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(position);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(ItemId::Chest, 1));
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };

        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        assert_eq!(
            world.get_block(IVec3::ZERO).map(|b| b.id),
            Some(BlockId::Chest)
        );
        assert_eq!(world.container(IVec3::ZERO), Some(&Container::default()));
    }

    #[test]
    fn placing_a_furnace_gives_it_an_empty_furnace() {
        // A generator and an induction furnace hold theirs as a furnace does
        for (item, block) in [
            (ItemId::Furnace, BlockId::Furnace),
            (ItemId::CombustionGenerator, BlockId::CombustionGenerator),
            (ItemId::InductionFurnace, BlockId::InductionFurnace),
            (ItemId::AirGenerator, BlockId::AirGenerator),
        ] {
            let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
            let position = Vec3::new(0.5, 0.5, 2.5);
            let camera = Transform::from_translation(position);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.inventory.inner.insert(0, stack(item, 1));
            world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                ..Default::default()
            };

            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

            assert_eq!(world.get_block(IVec3::ZERO).map(|b| b.id), Some(block));
            assert_eq!(world.furnace(IVec3::ZERO), Some(&Furnace::default()));
            assert_eq!(world.container(IVec3::ZERO), None);
        }
    }

    #[test]
    fn a_spawn_egg_makes_its_mob_appear_on_the_aimed_face_and_is_used_up() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        let position = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(position);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player
            .inventory
            .inner
            .insert(0, stack(ItemId::SheepSpawnEgg, 2));
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };

        let done =
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        // standing on the bottom of the cell in front of the stone, which stays empty
        assert_eq!(
            done.spawned,
            vec![SpawnedMob {
                kind: MobKind::Sheep,
                position: Vec3::new(0.5, MobKind::Sheep.size().y / 2.0, 0.5),
                size: None,
            }]
        );
        assert_eq!(world.get_block(IVec3::ZERO), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    /// A player holding a vine two blocks away from the stone at `stone` on the side `side`,
    /// right-clicking the face of the stone toward it. Returns what the world and the player
    /// become.
    fn place_a_vine_against(stone: IVec3, side: IVec3) -> (ChunkMap, Player) {
        place_against(ItemId::Vine, stone, side)
    }

    /// `place_a_vine_against`, with `item` in place of the vine.
    fn place_against(item: ItemId, stone: IVec3, side: IVec3) -> (ChunkMap, Player) {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(stone, stone, BlockId::Stone);
        world.take_changed_blocks();
        let stone_centre = stone.as_vec3() + HALF_BLOCK;
        let position = stone_centre + side.as_vec3() * 3.0;
        let up = if side.y == 0 { Vec3::Y } else { Vec3::X };
        let camera = Transform::from_translation(position).looking_at(stone_centre, up);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(item, 1));
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        (world, player)
    }

    /// The bug caught: a block laid at a distance (the agents' `build`) turned otherwise than a
    /// hand turns it from the same side.
    #[test]
    fn every_block_placed_from_a_side_turns_as_a_hand_turns_it_from_there() {
        let stone = IVec3::new(0, 0, -3);
        let mut turning = 0;
        for item in ItemId::all() {
            let ItemType::Block(id) = item.get_default_type() else {
                continue;
            };
            for side in [IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X] {
                let (world, _) = place_against(item, stone, side);
                // a hand may place another block (a torch on a wall), or none (a plant)
                let Some(placed) = world.get_block(stone + side).filter(|b| b.id == id) else {
                    continue;
                };
                let laid = placed_from(id, side).unwrap_or_else(|| panic!("{id:?} from {side}"));
                assert_eq!(
                    (laid.direction, laid.level & !state::HINGE_RIGHT),
                    (placed.direction, placed.level & !state::HINGE_RIGHT),
                    "{id:?} from {side}"
                );
                if side_placed_from(placed).is_some() {
                    turning += 1;
                    assert_eq!(side_placed_from(placed), Some(side), "{id:?} from {side}");
                }
            }
        }
        assert!(turning > 0, "some block turns");
    }

    #[test]
    fn a_wide_painting_hangs_on_two_cells_of_the_wall_and_a_click_shows_the_next_canvas() {
        // seen from the south, looking north at the wall: the right half to the east
        let stone = IVec3::new(0, 0, -3);
        let (mut world, mut player) = place_against(ItemId::WidePainting, stone, IVec3::Z);
        let left = world.get_block(stone + IVec3::Z).copied().unwrap();
        let right = world
            .get_block(stone + IVec3::Z + IVec3::X)
            .copied()
            .unwrap();
        assert_eq!(left.id, BlockId::ValleyPainting);
        assert_eq!(right.id, BlockId::ValleyPaintingRight);
        assert_eq!(left.direction, BlockDirection::Front);
        assert!(player.inventory.inner.is_empty());
        // a click on the right half
        player.place_wait_ms = 0;
        let camera = Transform::from_translation(player.position)
            .looking_at(stone.as_vec3() + Vec3::new(1.5, 0.5, 1.1), Vec3::Y);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(
            world.get_block(stone + IVec3::Z).unwrap().id,
            BlockId::SeascapePainting
        );
        assert_eq!(
            world.get_block(stone + IVec3::Z + IVec3::X).unwrap().id,
            BlockId::SeascapePaintingRight
        );
    }

    #[test]
    fn an_item_frame_is_hung_on_a_side_only_and_a_click_on_it_is_told_to_the_server() {
        let stone = IVec3::new(0, 0, -3);
        let (world, _) = place_against(ItemId::ItemFrame, stone, IVec3::Y);
        assert!(world.get_block(stone + IVec3::Y).is_none());
        let (mut world, mut player) = place_against(ItemId::ItemFrame, stone, IVec3::Z);
        assert_eq!(
            world.get_block(stone + IVec3::Z).unwrap().id,
            BlockId::ItemFrame
        );
        player.place_wait_ms = 0;
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera: Transform::from_translation(player.position)
                .looking_at(stone.as_vec3() + Vec3::new(0.5, 0.5, 1.0), Vec3::Y),
            ..Default::default()
        };
        let done =
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(done.displays, vec![stone + IVec3::Z]);
    }

    #[test]
    fn a_vine_placed_against_a_side_hangs_toward_that_block() {
        let stone = IVec3::new(0, 0, -3);
        for (side, toward_the_stone) in [
            (IVec3::Z, BlockDirection::Front),
            (IVec3::NEG_Z, BlockDirection::Back),
            (IVec3::X, BlockDirection::Left),
            (IVec3::NEG_X, BlockDirection::Right),
        ] {
            let (world, player) = place_a_vine_against(stone, side);
            assert_eq!(
                world.get_block(stone + side).copied(),
                Some(BlockData::new(BlockId::Vine, toward_the_stone)),
                "{side}"
            );
            assert!(player.inventory.inner.is_empty(), "{side}");
        }
    }

    #[test]
    fn a_torch_placed_against_a_side_leans_on_it_and_one_placed_on_top_stands() {
        let stone = IVec3::new(0, 0, -3);
        for (side, toward_the_stone) in [
            (IVec3::Z, BlockDirection::Front),
            (IVec3::NEG_Z, BlockDirection::Back),
            (IVec3::X, BlockDirection::Left),
            (IVec3::NEG_X, BlockDirection::Right),
        ] {
            let (world, player) = place_against(ItemId::Torch, stone, side);
            assert_eq!(
                world.get_block(stone + side).copied(),
                Some(BlockData::new(BlockId::WallTorch, toward_the_stone)),
                "{side}"
            );
            assert!(player.inventory.inner.is_empty(), "{side}");
        }
        let (world, _) = place_against(ItemId::Torch, stone, IVec3::Y);
        assert_eq!(
            world.get_block(stone + IVec3::Y).copied(),
            Some(BlockData::new(BlockId::Torch, BlockDirection::Front))
        );
    }

    #[test]
    fn a_torch_in_the_off_hand_is_placed_beside_a_pickaxe_but_not_beside_a_block() {
        let stone = IVec3::new(0, 0, -3);
        let place = |main: Option<ItemId>| {
            let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
            world.fill_box(stone, stone, BlockId::Stone);
            let position = stone.as_vec3() + HALF_BLOCK + Vec3::Z * 3.0;
            let camera =
                Transform::from_translation(position).looking_at(position - Vec3::Z, Vec3::Y);
            let mut player = Player::new(1, "miner".to_string(), position, camera);
            if let Some(main) = main {
                player.inventory.inner.insert(0, stack(main, 1));
            }
            player
                .inventory
                .inner
                .insert(OFFHAND_SLOT, stack(ItemId::Torch, 2));
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                ..Default::default()
            };
            let done = simulate_player_block_interactions(
                &mut player,
                &mut world,
                &input,
                CallerType::Server,
            );
            (
                world.get_block(stone + IVec3::Z).map(|b| b.id),
                player,
                done,
            )
        };
        for main in [None, Some(ItemId::IronPickaxe)] {
            let (placed, player, done) = place(main);
            assert_eq!(placed, Some(BlockId::WallTorch), "{main:?}");
            assert_eq!(player.inventory.inner[&OFFHAND_SLOT].nb, 1, "{main:?}");
            assert_eq!(done.placed, vec![ItemId::Torch]);
            // The left hand placed it: it is the one the others see swing (#216)
            assert_eq!(player.hand_uses, HandUses { main: 0, off: 1 }, "{main:?}");
        }
        let (placed, player, _) = place(Some(ItemId::Dirt));
        assert_eq!(placed, Some(BlockId::Dirt));
        assert_eq!(player.inventory.inner[&OFFHAND_SLOT].nb, 2);
        assert_eq!(player.hand_uses, HandUses { main: 1, off: 0 });
    }

    /// A player south of a stone at the origin, right-clicking its top with `item`.
    fn place_on_the_floor(item: ItemId, world: &mut ChunkMap) -> (Player, BlockInteractions) {
        world.fill_box(IVec3::new(-2, 0, -4), IVec3::new(2, 0, 3), BlockId::Stone);
        world.take_changed_blocks();
        let position = Vec3::new(0.5, 1.9, 2.5);
        let camera =
            Transform::from_translation(position).looking_at(Vec3::new(0.5, 1.0, 0.5), Vec3::Y);
        let mut player = Player::new(1, "sleeper".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(item, 1));
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        let done =
            simulate_player_block_interactions(&mut player, world, &input, CallerType::Server);
        (player, done)
    }

    #[test]
    fn a_bed_is_two_blocks_its_head_away_from_the_player_and_breaks_whole() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        let (player, _) = place_on_the_floor(ItemId::BlueBedroll, &mut world);
        let (foot, head) = (IVec3::new(0, 1, 0), IVec3::new(0, 1, -1));
        let foot_block = *world.get_block(foot).unwrap();
        let head_block = *world.get_block(head).unwrap();
        assert_eq!(foot_block.id, BlockId::BlueBedroll);
        assert_eq!(head_block.id, BlockId::BlueBedroll);
        // both turned toward the player, the head marked
        assert_eq!(foot_block.direction, BlockDirection::Back);
        assert_eq!(head_block.direction, BlockDirection::Back);
        assert_eq!((foot_block.level, head_block.level), (0, BED_HEAD));
        assert!(player.inventory.inner.is_empty());
        let at = |pos| world.get_block(pos).copied();
        assert_eq!(bed_other_half(foot, &foot_block, at), Some(head));
        assert_eq!(bed_other_half(head, &head_block, at), Some(foot));
        assert_eq!(crate::world::decor::bed_foot(head, &head_block, at), foot);

        // broken by its head, the whole bed goes, and drops once
        let mut breaker = Player::new(
            2,
            "breaker".into(),
            Vec3::new(0.5, 2.0, -3.5),
            Transform::default(),
        );
        breaker.game_mode = crate::players::game_mode::GameMode::Creative;
        let camera = Transform::from_translation(Vec3::new(0.5, 2.0, -3.5))
            .looking_at(head.as_vec3() + Vec3::new(0.5, 0.2, 0.9), Vec3::Y);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::LeftClick].into(),
            camera,
            delta_ms: 200,
            ..Default::default()
        };
        let done = simulate_player_block_interactions(
            &mut breaker,
            &mut world,
            &input,
            CallerType::Server,
        );
        assert_eq!(done.broken.len(), 1, "{:?}", done.broken);
        assert_eq!(world.get_block(foot), None);
        assert_eq!(world.get_block(head), None);
    }

    #[test]
    fn a_bed_whose_head_has_no_room_is_refused_and_kept() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(IVec3::new(0, 1, -1), IVec3::new(0, 1, -1), BlockId::Dirt);
        let (player, _) = place_on_the_floor(ItemId::Bedroll, &mut world);
        assert_eq!(world.get_block(IVec3::new(0, 1, 0)), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn a_torch_with_nothing_to_hold_it_is_refused_and_kept() {
        let stone = IVec3::new(0, 0, -3);
        // under a block, with air below
        let (world, player) = place_against(ItemId::Torch, stone, IVec3::NEG_Y);
        assert_eq!(world.get_block(stone - IVec3::Y), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
        // against the side of a block that is not whole
        let lantern = IVec3::new(0, 0, -3);
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.set_block(
            lantern,
            BlockData::new(BlockId::Lantern, BlockDirection::Front),
        );
        let position = lantern.as_vec3() + Vec3::new(0.5, 0.3, 3.5);
        let camera = Transform::from_translation(position)
            .looking_at(lantern.as_vec3() + Vec3::new(0.5, 0.3, 0.5), Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(ItemId::Torch, 1));
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(world.get_block(lantern + IVec3::Z), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn the_torches_a_broken_block_held_fall_with_it_and_drop() {
        let (mut player, mut world, input) = left_click_on(BlockId::Dirt);
        let torch = |id, direction| BlockData::new(id, direction);
        // on top of it, on two of its sides, and one beside it held by another block
        let on_top = TARGET + IVec3::Y;
        let east = TARGET + IVec3::X;
        let west = TARGET + IVec3::NEG_X;
        let elsewhere = TARGET + IVec3::NEG_Z;
        world.set_block(on_top, torch(BlockId::Torch, BlockDirection::Front));
        world.set_block(east, torch(BlockId::WallTorch, BlockDirection::Left));
        world.set_block(west, torch(BlockId::WallTorch, BlockDirection::Right));
        world.set_block(elsewhere, torch(BlockId::WallTorch, BlockDirection::Front));
        let mut broken = Vec::new();
        for _ in 0..hand_hits(BlockId::Dirt) {
            let done = simulate_player_block_interactions(
                &mut player,
                &mut world,
                &input,
                CallerType::Server,
            );
            broken.extend(done.broken);
        }
        let mut fallen: Vec<_> = broken.iter().map(|b| (b.position, b.block)).collect();
        fallen.sort_by_key(|(position, _)| position.to_array());
        let mut expected = vec![
            (TARGET, BlockId::Dirt),
            (on_top, BlockId::Torch),
            (east, BlockId::WallTorch),
            (west, BlockId::WallTorch),
        ];
        expected.sort_by_key(|(position, _)| position.to_array());
        assert_eq!(fallen, expected);
        assert!(broken.iter().all(|b| b.harvested));
        for cell in [on_top, east, west] {
            assert_eq!(world.get_block(cell), None, "{cell}");
        }
        assert_eq!(world.get_block(elsewhere).unwrap().id, BlockId::WallTorch);
    }

    #[test]
    fn a_furnace_or_a_chest_faces_the_player_who_placed_it() {
        let stone = IVec3::new(0, 0, -3);
        for (side, toward_the_player) in [
            (IVec3::Z, BlockDirection::Back),
            (IVec3::NEG_Z, BlockDirection::Front),
            (IVec3::X, BlockDirection::Right),
            (IVec3::NEG_X, BlockDirection::Left),
        ] {
            let (world, _) = place_against(ItemId::Furnace, stone, side);
            assert_eq!(
                world.get_block(stone + side).copied(),
                Some(BlockData::new(BlockId::Furnace, toward_the_player)),
                "{side}"
            );
            let (world, _) = place_against(ItemId::Chest, stone, side);
            assert_eq!(
                world.get_block(stone + side).copied(),
                Some(BlockData::new(BlockId::Chest, toward_the_player)),
                "{side}"
            );
        }
    }

    /// The bug caught: every part of a vehicle placed by hand faced the front, whatever it was
    /// placed against (`docs/rfcs/space-living.md`, 5.1).
    #[test]
    fn a_part_of_a_vehicle_faces_away_from_the_block_it_is_placed_against() {
        use crate::vehicles::parts::{facing, PartKind};
        let stone = IVec3::new(0, 0, -3);
        let six_way: Vec<ItemId> = ItemId::all()
            .filter(|item| match item.get_default_type() {
                ItemType::Block(id) => PartKind::of(id).is_some_and(PartKind::faces_six_ways),
                _ => false,
            })
            .collect();
        assert!(!six_way.is_empty());
        for item in six_way {
            for side in [IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_X] {
                let (world, _) = place_against(item, stone, side);
                let placed = world.get_block(stone + side).copied();
                let placed = placed.unwrap_or_else(|| panic!("{item:?} against {side}"));
                assert_eq!(facing(&placed), side, "{item:?} against {side}");
            }
        }
        // a helm faces the way its placer looks: toward the stone
        let helm = ItemId::from_name("vehicle_helm").expect("the helm");
        for side in [IVec3::Z, IVec3::NEG_X] {
            let (world, _) = place_against(helm, stone, side);
            let placed = world.get_block(stone + side).copied().unwrap();
            assert_eq!(placed.direction.offset(), -side, "the helm against {side}");
        }
    }

    #[test]
    fn an_electrical_block_with_a_front_faces_the_player_who_placed_it_as_a_furnace_does() {
        let stone = IVec3::new(0, 0, -3);
        let block_of = |item: ItemId| match item.get_default_type() {
            ItemType::Block(id) => Some(id),
            _ => None,
        };
        let fronted: Vec<ItemId> = ItemId::all()
            .filter(|&item| {
                block_of(item)
                    .and_then(BlockId::power)
                    .is_some_and(PowerKind::faces_placer)
            })
            .collect();
        assert!(!fronted.is_empty());
        for side in [IVec3::Z, IVec3::NEG_Z, IVec3::X, IVec3::NEG_X] {
            let (world, _) = place_against(ItemId::Furnace, stone, side);
            let toward_the_player = world.get_block(stone + side).unwrap().direction;
            for &item in &fronted {
                let (world, _) = place_against(item, stone, side);
                let placed = world.get_block(stone + side).copied();
                assert_eq!(
                    placed.map(|b| (b.id, b.direction)),
                    Some((block_of(item).unwrap(), toward_the_player)),
                    "{item:?} placed from {side}"
                );
            }
        }
    }

    #[test]
    fn a_funnel_points_into_the_block_it_is_placed_against_and_a_conveyor_away_from_the_player() {
        let stone = IVec3::new(0, 0, -3);
        for (side, toward_the_stone) in [
            (IVec3::Z, BlockDirection::Front),
            (IVec3::X, BlockDirection::Left),
        ] {
            let (world, _) = place_against(ItemId::Funnel, stone, side);
            let funnel = *world.get_block(stone + side).unwrap();
            assert_eq!(
                (funnel.id, funnel.direction, funnel.level),
                (BlockId::Funnel, toward_the_stone, 0)
            );
            assert_eq!(signal::facing(&funnel), -side);
            // as a furnace faces the player, a harvester does, and a conveyor carries away
            let (world, _) = place_against(ItemId::Harvester, stone, side);
            assert_eq!(
                world.get_block(stone + side).unwrap().direction,
                signal::opposite(toward_the_stone)
            );
            let (world, _) = place_against(ItemId::Conveyor, stone, side);
            assert_eq!(
                world.get_block(stone + side).unwrap().direction,
                toward_the_stone
            );
        }
        let (world, _) = place_against(ItemId::Funnel, stone, IVec3::Y);
        let funnel = *world.get_block(stone + IVec3::Y).unwrap();
        assert_eq!(signal::facing(&funnel), IVec3::NEG_Y);
    }

    #[test]
    fn a_gravity_crystal_is_held_by_any_face_of_the_block_it_is_placed_against() {
        let stone = IVec3::new(0, 0, -3);
        for side in signal::SIDES {
            let (world, player) = place_against(ItemId::GravityCrystal, stone, side);
            let crystal = *world.get_block(stone + side).unwrap();
            assert_eq!(crystal.id, BlockId::GravityCrystal, "{side}");
            assert_eq!(signal::facing(&crystal), -side, "{side}");
            assert_eq!(signal::support(&crystal), Some(-side), "{side}");
            let indexed = world.crystals_of_chunk(global_block_to_chunk_pos(&(stone + side)));
            assert_eq!(
                indexed,
                [crate::world::crystals::Crystal {
                    cell: stone + side,
                    pull: crate::gravity::Gravity::from_pull(-side).unwrap(),
                    lit: true,
                }],
                "{side}"
            );
            assert!(player.inventory.inner.is_empty(), "{side}");
        }
    }

    #[test]
    fn a_vine_aimed_at_a_top_or_bottom_face_is_refused_and_kept() {
        let stone = IVec3::new(0, 0, -3);
        for side in [IVec3::Y, IVec3::NEG_Y] {
            let (mut world, player) = place_a_vine_against(stone, side);
            assert_eq!(world.get_block(stone + side), None, "{side}");
            assert_eq!(player.inventory.inner[&0].nb, 1, "{side}");
            // the server re-states the cell a client may have predicted a vine in
            assert_eq!(world.take_changed_blocks(), vec![stone + side], "{side}");
        }
    }

    #[test]
    fn a_broken_chest_hands_its_contents_over_with_it() {
        let (mut player, mut world, input) = left_click_on(BlockId::Chest);
        let mut contents = Container::default();
        contents.slots[4] = Some(stack(ItemId::Stone, 10));
        world.insert_container(TARGET, contents.clone());

        let broken = break_chest(&mut player, &mut world, &input);

        assert!(world.get_block(TARGET).is_none());
        assert_eq!(world.container(TARGET), None);
        assert_eq!(
            broken,
            vec![BrokenBlock {
                position: TARGET,
                block: BlockId::Chest,
                contents: Some(contents),
                furnace: None,
                harvested: true,
            }]
        );
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn a_broken_furnace_hands_its_stacks_over_with_it() {
        for id in [BlockId::Furnace, BlockId::LitFurnace] {
            let (mut player, mut world, input) = left_click_on(id);
            let furnace = Furnace {
                input: Some(stack(ItemId::Sand, 3)),
                fuel: Some(stack(ItemId::Coal, 2)),
                output: Some(stack(ItemId::Glass, 1)),
                burn_left: 40,
                ..Default::default()
            };
            world.insert_furnace(TARGET, furnace.clone());

            let broken: Vec<BrokenBlock> = (0..hand_hits(id))
                .flat_map(|_| {
                    simulate_player_block_interactions(
                        &mut player,
                        &mut world,
                        &input,
                        CallerType::Server,
                    )
                    .broken
                })
                .collect();

            assert_eq!(world.furnace(TARGET), None, "{id:?}");
            assert_eq!(
                broken,
                vec![BrokenBlock {
                    position: TARGET,
                    block: id,
                    contents: None,
                    furnace: Some(furnace),
                    // without a pickaxe, the furnace itself drops nothing
                    harvested: false,
                }],
                "{id:?}"
            );
        }
    }

    #[test]
    fn a_chest_whose_contents_are_unknown_breaks_like_any_block() {
        let (mut player, mut world, input) = left_click_on(BlockId::Chest);
        let broken = break_chest(&mut player, &mut world, &input);
        assert!(world.get_block(TARGET).is_none());
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].contents, None);
    }

    /// Hits the block at `TARGET` until it breaks, holding `held` in the selected slot, and
    /// returns the hits it took and what breaking it gave.
    fn break_holding(id: BlockId, held: Option<ItemStack>) -> (u32, Player, BrokenBlock) {
        let (mut player, mut world, input) = left_click_on(id);
        if let Some(held) = held {
            player.inventory.inner.insert(input.hotbar_slot, held);
        }
        for hits in 1..=hand_hits(id) {
            let mut done = simulate_player_block_interactions(
                &mut player,
                &mut world,
                &input,
                CallerType::Server,
            );
            if let Some(broken) = done.broken.pop() {
                return (hits, player, broken);
            }
        }
        panic!("{id:?} not broken by {held:?}");
    }

    fn tool(item_id: ItemId) -> Option<ItemStack> {
        Some(stack(item_id, 1))
    }

    #[test]
    fn a_tool_breaks_the_blocks_it_is_made_for_faster() {
        for (block, item) in [
            (BlockId::Stone, ItemId::WoodenPickaxe),
            (BlockId::OakLog, ItemId::WoodenAxe),
            (BlockId::Dirt, ItemId::WoodenShovel),
            (BlockId::OakLeaves, ItemId::WoodenHoe),
        ] {
            let (by_hand, ..) = break_holding(block, None);
            let (with_tool, ..) = break_holding(block, tool(item));
            let made_for = item.tool().unwrap();
            assert_eq!(by_hand, hand_hits(block));
            assert_eq!(
                Some(with_tool),
                block.break_hits(Some(made_for), made_for.speed),
                "{block:?} with {item:?}"
            );
            assert!(with_tool < by_hand, "{block:?} with {item:?}");
        }
    }

    #[test]
    fn a_tool_breaks_other_blocks_like_a_hand() {
        for (block, item) in [
            (BlockId::Dirt, ItemId::WoodenPickaxe),
            (BlockId::Stone, ItemId::WoodenAxe),
            (BlockId::Glass, ItemId::WoodenShovel),
        ] {
            let (by_hand, ..) = break_holding(block, None);
            let (with_tool, ..) = break_holding(block, tool(item));
            assert_eq!(with_tool, by_hand, "{block:?} with {item:?}");
        }
    }

    #[test]
    fn stone_drops_its_items_only_when_broken_with_a_pickaxe() {
        for (held, harvested) in [
            (None, false),
            (Some(stack(ItemId::Dirt, 5)), false),
            (tool(ItemId::WoodenAxe), false),
            (tool(ItemId::WoodenPickaxe), true),
        ] {
            for block in [BlockId::Stone, BlockId::Cobblestone, BlockId::Furnace] {
                let (.., broken) = break_holding(block, held);
                assert_eq!(broken.harvested, harvested, "{block:?} with {held:?}");
            }
        }
        // A block that needs no tool always drops its items
        assert!(break_holding(BlockId::Dirt, None).2.harvested);
        assert!(
            break_holding(BlockId::Dirt, tool(ItemId::WoodenPickaxe))
                .2
                .harvested
        );
    }

    #[test]
    fn in_creative_a_block_breaks_at_the_first_hit_but_bedrock_never() {
        for (block, broken) in [(BlockId::Obsidian, true), (BlockId::Bedrock, false)] {
            let (mut player, mut world, input) = left_click_on(block);
            player.game_mode = GameMode::Creative;
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
            assert_eq!(world.get_block(TARGET).is_none(), broken, "{block:?}");
        }
    }

    #[test]
    fn in_creative_the_button_held_breaks_a_block_every_break_delay_and_a_click_only_one() {
        let row = |world: &mut ChunkMap| {
            world.fill_box(TARGET + IVec3::NEG_Z * 3, TARGET, BlockId::Stone);
            world.take_changed_blocks();
        };
        let standing = |world: &ChunkMap| {
            (0..4)
                .filter(|&i| world.get_block(TARGET + IVec3::NEG_Z * i).is_some())
                .count()
        };
        for delta_ms in [7, 16, 33] {
            let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
            player.game_mode = GameMode::Creative;
            row(&mut world);
            input.delta_ms = delta_ms;
            // Held: the first block breaks at the first hit, each next one a pause later
            let mut broken_at = Vec::new();
            let mut held_ms = 0;
            while held_ms < HIT_MS + 2 * BREAK_DELAY_MS + delta_ms {
                held_ms += delta_ms;
                let done = simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &input,
                    CallerType::Server,
                );
                broken_at.extend(done.broken.iter().map(|_| held_ms));
            }
            assert_eq!(broken_at.len(), 3, "{delta_ms} ms: {broken_at:?}");
            for pair in broken_at.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(
                    gap + delta_ms > BREAK_DELAY_MS && gap < BREAK_DELAY_MS + delta_ms,
                    "{delta_ms} ms: {broken_at:?}"
                );
            }

            // A click of 150 ms breaks the aimed block only; the next click the next one
            let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
            player.game_mode = GameMode::Creative;
            row(&mut world);
            input.delta_ms = delta_ms;
            let mut released = input.clone();
            released.inputs.clear();
            for left in [3, 2] {
                for _ in 0..150 / delta_ms {
                    simulate_player_block_interactions(
                        &mut player,
                        &mut world,
                        &input,
                        CallerType::Server,
                    );
                }
                assert_eq!(standing(&world), left, "{delta_ms} ms");
                simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &released,
                    CallerType::Server,
                );
            }
        }
    }

    #[test]
    fn a_better_tier_breaks_stone_faster() {
        // Stone, of hardness 1.5, takes 1.5 s × 20 ticks / the speed of the tier: 1.15 s with
        // a wooden pickaxe, 0.6 with a stone one, as in Minecraft
        for (item, hits) in [
            (ItemId::WoodenPickaxe, 23),
            (ItemId::StonePickaxe, 12),
            (ItemId::IronPickaxe, 8),
            (ItemId::DiamondPickaxe, 6),
            (ItemId::GoldenPickaxe, 4),
        ] {
            let (with_tool, ..) = break_holding(BlockId::Stone, tool(item));
            assert_eq!(with_tool, hits, "{item:?}");
        }
    }

    #[test]
    fn an_ore_drops_its_items_only_when_broken_with_a_pickaxe_of_its_level() {
        for (block, item, harvested) in [
            (BlockId::IronOre, ItemId::WoodenPickaxe, false),
            (BlockId::IronOre, ItemId::GoldenPickaxe, false),
            (BlockId::IronOre, ItemId::StonePickaxe, true),
            (BlockId::DiamondOre, ItemId::StonePickaxe, false),
            (BlockId::DiamondOre, ItemId::IronPickaxe, true),
        ] {
            let (.., broken) = break_holding(block, tool(item));
            assert_eq!(broken.harvested, harvested, "{block:?} with {item:?}");
        }
    }

    #[test]
    fn each_broken_block_wears_the_held_tool() {
        for (block, item, wear) in [
            (BlockId::Stone, ItemId::WoodenPickaxe, 1),
            // A tool wears out on any block, not only on those it is made for
            (BlockId::Stone, ItemId::WoodenShovel, 1),
            (BlockId::OakLeaves, ItemId::WoodenHoe, 1),
            // but not on the plants that break at once
            (BlockId::Poppy, ItemId::WoodenAxe, 0),
        ] {
            let (_, player, _) = break_holding(block, tool(item));
            assert_eq!(
                player.inventory.inner[&0].item_type,
                ItemType::Tool { wear },
                "{block:?} with {item:?}"
            );
        }
    }

    /// The weapons that only strike in creative: there they break nothing but the beds.
    const BLADES: [ItemId; 4] = [
        ItemId::IronSword,
        ItemId::Spear,
        ItemId::Mace,
        ItemId::Dagger,
    ];

    #[test]
    fn in_survival_a_sword_a_spear_a_mace_or_a_dagger_breaks_a_block() {
        for item in BLADES {
            for block in [BlockId::OakLeaves, BlockId::Stone, BlockId::OakLog] {
                let (mut player, mut world, input) = left_click_on(block);
                player.game_mode = GameMode::Survival;
                player
                    .inventory
                    .inner
                    .insert(input.hotbar_slot, stack(item, 1));
                assert!(aims_at_breakable(&player, &world, &input), "{item:?}");
                let mut broken = Vec::new();
                for _ in 0..=hand_hits(block) {
                    broken.extend(
                        simulate_player_block_interactions(
                            &mut player,
                            &mut world,
                            &input,
                            CallerType::Server,
                        )
                        .broken,
                    );
                }
                assert!(!broken.is_empty(), "{item:?} on {block:?}");
                assert_eq!(world.get_block(TARGET), None, "{item:?} on {block:?}");
            }
        }
    }

    #[test]
    fn in_creative_a_sword_a_spear_a_mace_or_a_dagger_breaks_no_block_nor_starts_its_cracks() {
        for item in BLADES {
            let mode = GameMode::Creative;
            for block in [BlockId::OakLeaves, BlockId::Stone, BlockId::OakLog] {
                let (mut player, mut world, input) = left_click_on(block);
                player.game_mode = mode;
                let held = stack(item, 1);
                player.inventory.inner.insert(input.hotbar_slot, held);
                assert!(!aims_at_breakable(&player, &world, &input), "{item:?}");
                for _ in 0..=hand_hits(block) {
                    let done = simulate_player_block_interactions(
                        &mut player,
                        &mut world,
                        &input,
                        CallerType::Server,
                    );
                    assert!(done.broken.is_empty(), "{item:?} on {block:?} in {mode:?}");
                }
                let left = world.get_block(TARGET).copied();
                assert_eq!(
                    left.map(|b| (b.id, world.cracks().progress(TARGET))),
                    Some((block, 0)),
                    "{item:?}"
                );
                assert_eq!(player.inventory.inner[&input.hotbar_slot], held);
            }
        }
    }

    #[test]
    fn a_sword_a_spear_a_mace_or_a_dagger_breaks_a_bed() {
        for item in BLADES {
            let (mut player, mut world, input) = left_click_on(BlockId::Bedroll);
            player
                .inventory
                .inner
                .insert(input.hotbar_slot, stack(item, 1));
            assert!(aims_at_breakable(&player, &world, &input), "{item:?}");
            let mut broken = Vec::new();
            for _ in 0..=hand_hits(BlockId::Bedroll) {
                broken.extend(
                    simulate_player_block_interactions(
                        &mut player,
                        &mut world,
                        &input,
                        CallerType::Server,
                    )
                    .broken,
                );
            }
            assert!(!broken.is_empty(), "{item:?}");
        }
    }

    #[test]
    fn an_axe_still_breaks_blocks_and_a_throwing_axe_as_a_hand() {
        for (item, block) in [
            (ItemId::IronAxe, BlockId::OakLog),
            (ItemId::IronAxe, BlockId::Stone),
            (ItemId::ThrowingAxe, BlockId::OakLeaves),
        ] {
            let (mut player, mut world, input) = left_click_on(block);
            player
                .inventory
                .inner
                .insert(input.hotbar_slot, stack(item, 1));
            assert!(aims_at_breakable(&player, &world, &input), "{item:?}");
            let mut broken = Vec::new();
            for _ in 0..=hand_hits(block) {
                broken.extend(
                    simulate_player_block_interactions(
                        &mut player,
                        &mut world,
                        &input,
                        CallerType::Server,
                    )
                    .broken,
                );
            }
            assert!(!broken.is_empty(), "{item:?} on {block:?}");
        }
    }

    #[test]
    fn the_held_blow_charges_on_no_block_its_click_would_break() {
        use crate::players::fencing::{Fencing, Hands};
        // `held` held 800 ms on `block` (none: on the air) by a player in `mode`: whether the
        // hands break, and whether the held blow charged
        let hold = |held: ItemId, block: Option<BlockId>, mode: GameMode| {
            let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
            if block.is_none() {
                world.remove_block(TARGET);
            } else if let Some(block) = block.filter(|&block| block != BlockId::Stone) {
                world.fill_box(TARGET, TARGET, block);
            }
            player.game_mode = mode;
            player.on_ground = true;
            player
                .inventory
                .inner
                .insert(input.hotbar_slot, stack(held, 1));
            input.delta_ms = 10;
            let mut fencing = Fencing::default();
            let mut breaks = false;
            for _ in 0..80 {
                let hands = Hands::of(&player, &input, &world);
                breaks |= hands.breaks;
                fencing.step(&hands);
            }
            (breaks, fencing.charging())
        };
        let (axe, sword) = (ItemId::IronAxe, ItemId::IronSword);
        let log = Some(BlockId::OakLog);
        // An axe on a tree chops the tree, in survival and in creative
        assert_eq!(hold(axe, log, GameMode::Survival), (true, false));
        assert_eq!(hold(axe, log, GameMode::Creative), (true, false));
        // On the air, or where it may not build (an arena), it charges its chop
        assert_eq!(hold(axe, None, GameMode::Survival), (false, true));
        assert_eq!(hold(axe, log, GameMode::Adventure), (false, true));
        // In survival a sword mines the block it aims at; in creative it charges its lunge on
        // the floor or a wall, but not on a bed, which it breaks
        let stone = Some(BlockId::Stone);
        assert_eq!(hold(sword, stone, GameMode::Survival), (true, false));
        assert_eq!(hold(sword, stone, GameMode::Creative), (false, true));
        assert_eq!(hold(sword, log, GameMode::Creative), (false, true));
        assert_eq!(hold(sword, None, GameMode::Survival), (false, true));
        let bed = Some(BlockId::Bedroll);
        assert_eq!(hold(sword, bed, GameMode::Creative), (true, false));
        assert_eq!(hold(ItemId::Mace, stone, GameMode::Creative), (false, true));
        // A pickaxe has no held blow: it mines
        assert_eq!(
            hold(ItemId::IronPickaxe, stone, GameMode::Survival),
            (false, false)
        );
    }

    #[test]
    fn in_creative_breaking_a_block_wears_no_tool() {
        let durability = ItemId::WoodenPickaxe.tool().unwrap().durability;
        let worn = ItemStack {
            item_type: ItemType::Tool {
                wear: durability - 1,
            },
            ..stack(ItemId::WoodenPickaxe, 1)
        };
        let (mut player, mut world, input) = left_click_on(BlockId::Stone);
        player.game_mode = GameMode::Creative;
        player.inventory.inner.insert(input.hotbar_slot, worn);
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert!(world.get_block(TARGET).is_none());
        assert_eq!(player.inventory.inner[&input.hotbar_slot], worn);
    }

    #[test]
    fn a_tool_breaking_its_last_block_breaks_too() {
        let durability = ItemId::WoodenPickaxe.tool().unwrap().durability;
        let worn = ItemStack {
            item_type: ItemType::Tool {
                wear: durability - 1,
            },
            ..stack(ItemId::WoodenPickaxe, 1)
        };
        let (hits, player, broken) = break_holding(BlockId::Stone, Some(worn));
        // The last block still gets the tool's speed and its drops
        let pickaxe = ItemId::WoodenPickaxe.tool().unwrap();
        assert_eq!(
            Some(hits),
            BlockId::Stone.break_hits(Some(pickaxe), pickaxe.speed)
        );
        assert!(broken.harvested);
        assert!(player.inventory.inner.is_empty());
    }

    fn water(level: u8) -> BlockData {
        BlockData {
            level,
            ..BlockData::new(BlockId::Water, BlockDirection::Front)
        }
    }

    /// A player at the centre of block (0,0,0), looking down -Z, holding `held` in its first
    /// hotbar slot, before stone at `TARGET` and `blocks` placed in front of it. Returns them
    /// with the right click it sends.
    fn bucket_in_front_of(
        blocks: &[(IVec3, BlockData)],
        held: ItemStack,
    ) -> (Player, ChunkMap, PlayerFrameInput) {
        let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
        for &(position, block) in blocks {
            world.set_block(position, block);
        }
        world.take_changed_blocks();
        player.inventory.inner.insert(0, held);
        input.inputs = [NetworkAction::RightClick].into();
        (player, world, input)
    }

    fn right_click(
        player: &mut Player,
        world: &mut ChunkMap,
        input: &PlayerFrameInput,
    ) -> Vec<ItemStack> {
        simulate_player_block_interactions(player, world, input, CallerType::Server).dropped
    }

    /// What the player holds in slot `slot`.
    fn held(player: &Player, slot: u32) -> Option<(ItemId, u32)> {
        let stack = player.inventory.inner.get(&slot)?;
        Some((stack.item_id, stack.nb))
    }

    const IN_FRONT: IVec3 = IVec3::new(0, 0, -2);

    #[test]
    fn a_bucket_takes_the_aimed_water_source_and_becomes_a_water_bucket_in_any_mode() {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let (mut player, mut world, input) =
                bucket_in_front_of(&[(IN_FRONT, water(0))], stack(ItemId::Bucket, 1));
            player.game_mode = mode;

            let dropped = right_click(&mut player, &mut world, &input);

            assert_eq!(world.get_block(IN_FRONT), None, "{mode:?}");
            assert_eq!(world.take_changed_blocks(), vec![IN_FRONT], "{mode:?}");
            assert_eq!(held(&player, 0), Some((ItemId::WaterBucket, 1)), "{mode:?}");
            assert!(dropped.is_empty());
        }
    }

    #[test]
    fn a_bucket_takes_a_lava_source_into_a_lava_bucket_which_pours_it_back() {
        let lava = LAVA.at(0);
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(IN_FRONT, lava)], stack(ItemId::Bucket, 1));
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(IN_FRONT), None);
        assert_eq!(held(&player, 0), Some((ItemId::LavaBucket, 1)));

        // flowing lava is not taken
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(IN_FRONT, LAVA.at(2))], stack(ItemId::Bucket, 1));
        right_click(&mut player, &mut world, &input);
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)));

        let (mut player, mut world, input) = bucket_in_front_of(&[], stack(ItemId::LavaBucket, 1));
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(IN_FRONT), Some(&lava));
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)));
    }

    #[test]
    fn a_glass_vial_is_filled_at_a_water_source_which_stays() {
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(IN_FRONT, water(0))], stack(ItemId::GlassVial, 2));
        assert!(right_click(&mut player, &mut world, &input).is_empty());
        assert_eq!(world.get_block(IN_FRONT), Some(&water(0)));
        assert_eq!(held(&player, 0), Some((ItemId::GlassVial, 1)));
        assert_eq!(held(&player, 1), Some((ItemId::WaterVial, 1)));
    }

    #[test]
    fn a_bucket_of_a_stack_fills_into_the_inventory_or_is_handed_to_the_server() {
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(IN_FRONT, water(0))], stack(ItemId::Bucket, 3));
        // The hand keeps the other buckets: the first empty slot takes the water bucket
        player.inventory.inner.insert(1, stack(ItemId::Dirt, 64));
        assert!(right_click(&mut player, &mut world, &input).is_empty());
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 2)));
        assert_eq!(held(&player, 2), Some((ItemId::WaterBucket, 1)));

        // With no room left, the water bucket is handed to the server to drop
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(IN_FRONT, water(0))], stack(ItemId::Bucket, 3));
        for slot in 1..MAX_INVENTORY_SLOTS {
            player.inventory.inner.insert(slot, stack(ItemId::Dirt, 64));
        }
        let dropped = right_click(&mut player, &mut world, &input);
        assert_eq!(dropped, vec![stack(ItemId::WaterBucket, 1)]);
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 2)));
        assert_eq!(world.get_block(IN_FRONT), None);
    }

    #[test]
    fn a_bucket_aims_through_flowing_water_at_the_source_behind_it() {
        let near = IVec3::new(0, 0, -1);
        let (mut player, mut world, input) = bucket_in_front_of(
            &[(near, water(1)), (IN_FRONT, water(0))],
            stack(ItemId::Bucket, 1),
        );
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(near), Some(&water(1)));
        assert_eq!(world.get_block(IN_FRONT), None);
        assert_eq!(held(&player, 0), Some((ItemId::WaterBucket, 1)));
    }

    #[test]
    fn a_bucket_aimed_at_flowing_water_or_a_block_takes_nothing() {
        for blocks in [vec![(IN_FRONT, water(3))], vec![]] {
            let (mut player, mut world, input) =
                bucket_in_front_of(&blocks, stack(ItemId::Bucket, 1));

            right_click(&mut player, &mut world, &input);

            assert_eq!(world.get_block(IN_FRONT), blocks.first().map(|(_, b)| b));
            assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)), "{blocks:?}");
            // the server re-states the aimed stone
            assert_eq!(world.take_changed_blocks(), vec![TARGET], "{blocks:?}");
        }
    }

    #[test]
    fn a_bucket_takes_no_source_out_of_reach() {
        let far = IVec3::new(0, 0, -8);
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(far, water(0))], stack(ItemId::Bucket, 1));
        world.remove_block(TARGET);
        world.take_changed_blocks();

        right_click(&mut player, &mut world, &input);

        assert_eq!(world.get_block(far), Some(&water(0)));
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)));
        assert_eq!(world.take_changed_blocks(), vec![far]);
    }

    #[test]
    fn a_bucket_aims_as_on_main_reaching_five_blocks_and_seeing_twenty() {
        // A lone source straight ahead, `distance` blocks from the centre of the player
        let bucket_toward = |distance: i32| {
            let (mut player, _, input) = bucket_in_front_of(&[], stack(ItemId::Bucket, 1));
            let mut world =
                ChunkMap::with_loaded_region(IVec3::new(-16, -16, -48), IVec3::splat(15));
            let source = IVec3::new(0, 0, -distance);
            world.set_block(source, water(0));
            world.take_changed_blocks();
            let aimed = aim(
                &world,
                &input.camera,
                &player.position,
                input.view_mode,
                Some(ItemId::Bucket),
            )
            .map(|target| target.position);
            right_click(&mut player, &mut world, &input);
            (
                aimed,
                world.get_block(source).copied(),
                world.take_changed_blocks(),
            )
        };
        // Within reach, it fills
        let source = IVec3::new(0, 0, -5);
        assert_eq!(bucket_toward(5), (Some(source), None, vec![source]));
        // Beyond, the source is aimed at, kept and re-stated to the client
        let source = IVec3::new(0, 0, -6);
        assert_eq!(
            bucket_toward(6),
            (Some(source), Some(water(0)), vec![source])
        );
        // Beyond the 20 blocks rays go, but the gun's, it is not even aimed at
        assert_eq!(bucket_toward(25), (None, Some(water(0)), vec![]));
    }

    #[test]
    fn a_water_bucket_pours_a_source_against_the_aimed_face_and_becomes_a_bucket() {
        for (blocks, mode) in [
            (vec![], GameMode::Survival),
            (vec![], GameMode::Creative),
            // Flowing water there becomes a source
            (vec![(IN_FRONT, water(3))], GameMode::Survival),
        ] {
            let (mut player, mut world, input) =
                bucket_in_front_of(&blocks, stack(ItemId::WaterBucket, 1));
            player.game_mode = mode;

            right_click(&mut player, &mut world, &input);

            assert_eq!(world.get_block(IN_FRONT), Some(&water(0)), "{blocks:?}");
            assert_eq!(world.take_changed_blocks(), vec![IN_FRONT], "{blocks:?}");
            assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)), "{blocks:?}");
        }
    }

    #[test]
    fn water_poured_into_a_source_or_a_decoration_is_refused_and_the_water_bucket_kept() {
        let torch = BlockData::new(BlockId::Torch, BlockDirection::Front);
        for block in [water(0), torch] {
            let (mut player, mut world, mut input) =
                bucket_in_front_of(&[(IN_FRONT, block)], stack(ItemId::WaterBucket, 1));
            // Over the torch, at the stone
            let eyes = Vec3::new(0.5, 0.9, 0.5);
            player.position = eyes;
            input.camera = Transform::from_translation(eyes);

            right_click(&mut player, &mut world, &input);

            assert_eq!(world.get_block(IN_FRONT), Some(&block));
            assert_eq!(held(&player, 0), Some((ItemId::WaterBucket, 1)));
            // the server re-states the cell a client may have predicted water in
            assert_eq!(world.take_changed_blocks(), vec![IN_FRONT]);
        }
    }

    #[test]
    fn water_poured_into_an_unloaded_chunk_is_refused() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1));
        let player = place_across_a_chunk_border_holding(&mut world, ItemId::WaterBucket);
        assert_eq!(held(&player, 0), Some((ItemId::WaterBucket, 1)));
    }

    #[test]
    fn water_is_poured_where_the_player_stands_unlike_a_block() {
        for (item, poured) in [(ItemId::WaterBucket, Some(water(0))), (ItemId::Dirt, None)] {
            let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
            let floor = IVec3::new(0, -1, 0);
            world.fill_box(floor, floor, BlockId::Stone);
            let position = Vec3::splat(0.5);
            let camera = Transform::from_translation(position).looking_to(Vec3::NEG_Y, Vec3::Z);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.inventory.inner.insert(0, stack(item, 1));
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                ..Default::default()
            };

            right_click(&mut player, &mut world, &input);

            assert_eq!(world.get_block(IVec3::ZERO).copied(), poured, "{item:?}");
        }
    }

    /// The flint and steel held in the first slot, worn by `wear`.
    fn wear_of_lighter(player: &Player) -> Option<u32> {
        match player.inventory.inner.get(&0)? {
            ItemStack {
                item_id: ItemId::FlintAndSteel,
                item_type: ItemType::Tool { wear },
                ..
            } => Some(*wear),
            _ => None,
        }
    }

    fn lighter(wear: u32) -> ItemStack {
        ItemStack {
            item_type: ItemType::Tool { wear },
            ..stack(ItemId::FlintAndSteel, 1)
        }
    }

    const UNDER_IN_FRONT: IVec3 = IVec3::new(0, -1, -2);

    #[test]
    fn a_flint_and_steel_lights_a_fire_against_the_aimed_face_and_wears_once_per_press() {
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(UNDER_IN_FRONT, stone)], lighter(0));

        right_click(&mut player, &mut world, &input);

        let fire = BlockData::new(BlockId::Fire, BlockDirection::Front);
        assert_eq!(world.get_block(IN_FRONT), Some(&fire));
        assert_eq!(world.take_changed_blocks(), vec![IN_FRONT]);
        assert_eq!(wear_of_lighter(&player), Some(1));
        // held down, it lights nothing more, even once the fire is gone
        world.remove_block(IN_FRONT);
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(IN_FRONT), None);
        assert_eq!(wear_of_lighter(&player), Some(1));
    }

    #[test]
    fn a_flint_and_steel_lights_nothing_where_a_fire_would_not_stay_nor_in_water() {
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        for blocks in [vec![], vec![(UNDER_IN_FRONT, stone), (IN_FRONT, water(0))]] {
            let (mut player, mut world, input) = bucket_in_front_of(&blocks, lighter(0));

            right_click(&mut player, &mut world, &input);

            let fire = world
                .get_block(IN_FRONT)
                .is_some_and(|block| block.id == BlockId::Fire);
            assert!(!fire, "{blocks:?}");
            assert_eq!(wear_of_lighter(&player), Some(0), "{blocks:?}");
            assert_eq!(world.take_changed_blocks(), vec![IN_FRONT], "{blocks:?}");
        }
    }

    #[test]
    fn a_flint_and_steel_breaks_at_its_last_fire() {
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        let durability = ItemId::FlintAndSteel.durability().unwrap();
        let (mut player, mut world, input) =
            bucket_in_front_of(&[(UNDER_IN_FRONT, stone)], lighter(durability - 1));
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(IN_FRONT).map(|b| b.id), Some(BlockId::Fire));
        assert_eq!(player.inventory.inner.get(&0), None);
    }

    /// A player at the centre of block (0,0,0) left-clicking, in `mode`, holding `held`, with
    /// stone at `UNDER_IN_FRONT` and a fire on it, at `IN_FRONT`; it looks at the fire if
    /// `at_the_fire`, else straight down -Z at the stone at `TARGET`, over the fire.
    fn hitting_a_fire(
        mode: GameMode,
        held: Option<ItemStack>,
        at_the_fire: bool,
    ) -> (Player, ChunkMap, PlayerFrameInput) {
        let (mut player, mut world, mut input) = left_click_on(BlockId::Stone);
        player.game_mode = mode;
        if let Some(held) = held {
            player.inventory.inner.insert(input.hotbar_slot, held);
        }
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        world.set_block(UNDER_IN_FRONT, stone);
        world.set_block(
            IN_FRONT,
            BlockData::new(BlockId::Fire, BlockDirection::Front),
        );
        world.take_changed_blocks();
        if at_the_fire {
            let eye = input.camera.translation;
            input.camera = Transform::from_translation(eye)
                .looking_at(IN_FRONT.as_vec3() + Vec3::new(0.5, 0.2, 0.5), Vec3::Y);
        }
        (player, world, input)
    }

    #[test]
    fn a_hit_puts_out_a_fire_dropping_nothing_and_leaving_the_block_under_it() {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let (mut player, mut world, input) = hitting_a_fire(mode, None, true);
            let aimed = aimed_block(&player, &world, &input, INTERACTION_DISTANCE, |t| {
                t.position
            });
            assert_eq!(
                aimed.map(|t| t.block.id).ok(),
                Some(BlockId::Fire),
                "{mode:?}"
            );

            let done = simulate_player_block_interactions(
                &mut player,
                &mut world,
                &input,
                CallerType::Server,
            );

            assert_eq!(world.get_block(IN_FRONT), None, "{mode:?}");
            assert!(
                done.broken.is_empty() && done.dropped.is_empty(),
                "{mode:?}"
            );
            assert_eq!(world.take_changed_blocks(), vec![IN_FRONT], "{mode:?}");
            // The stone under it takes no hit, nor while the button is held a moment longer
            for _ in 0..(BREAK_DELAY_MS / HIT_MS - 1) {
                simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &input,
                    CallerType::Server,
                );
            }
            let under = world.get_block(UNDER_IN_FRONT).copied();
            assert_eq!(
                under.map(|b| (b.id, world.cracks().progress(UNDER_IN_FRONT))),
                Some((BlockId::Stone, 0))
            );
            assert!(world.take_changed_blocks().is_empty(), "{mode:?}");
            assert!(world.take_changed_cracks().is_empty(), "{mode:?}");
        }
    }

    #[test]
    fn a_hit_on_a_block_puts_out_the_fire_against_the_aimed_face_first() {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let (mut player, mut world, input) = hitting_a_fire(mode, None, false);
            let aimed = aimed_block(&player, &world, &input, INTERACTION_DISTANCE, |t| {
                t.position
            });
            assert_eq!(aimed.map(|t| t.position).ok(), Some(TARGET), "{mode:?}");

            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

            assert_eq!(world.get_block(IN_FRONT), None, "{mode:?}");
            let target = world.get_block(TARGET).copied();
            assert_eq!(
                target.map(|b| (b.id, world.cracks().progress(TARGET))),
                Some((BlockId::Stone, 0))
            );
        }
    }

    #[test]
    fn putting_out_a_fire_wears_no_tool_whatever_is_held() {
        for item in [
            ItemId::WoodenPickaxe,
            ItemId::IronSword,
            ItemId::FlintAndSteel,
        ] {
            for mode in [GameMode::Survival, GameMode::Creative] {
                let held = ItemStack {
                    item_type: ItemType::Tool { wear: 1 },
                    ..stack(item, 1)
                };
                let (mut player, mut world, input) = hitting_a_fire(mode, Some(held), true);

                simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &input,
                    CallerType::Server,
                );

                assert_eq!(world.get_block(IN_FRONT), None, "{item:?} in {mode:?}");
                let kept = player.inventory.inner.get(&input.hotbar_slot).copied();
                assert_eq!(kept, Some(held), "{item:?} in {mode:?}");
            }
        }
    }

    #[test]
    fn a_bucket_aimed_at_a_chest_opens_it_unless_sneaking() {
        for sneaking in [false, true] {
            let chest = BlockData::new(BlockId::Chest, BlockDirection::Front);
            let (mut player, mut world, mut input) =
                bucket_in_front_of(&[(TARGET, chest)], stack(ItemId::WaterBucket, 1));
            world.insert_container(TARGET, Container::default());
            if sneaking {
                input.inputs.insert(NetworkAction::SneakOrFlyDown);
            }

            right_click(&mut player, &mut world, &input);

            let poured = sneaking.then_some(water(0));
            assert_eq!(
                world.get_block(IN_FRONT).copied(),
                poured,
                "sneaking: {sneaking}"
            );
        }
    }

    #[test]
    fn a_bucket_acts_once_per_press_of_the_button() {
        let (mut player, mut world, mut input) =
            bucket_in_front_of(&[], stack(ItemId::WaterBucket, 1));
        input.delta_ms = 16;
        let mut released = input.clone();
        released.inputs.clear();

        // Poured; held a long while, the bucket does not take the water back
        for _ in 0..100 {
            right_click(&mut player, &mut world, &input);
        }
        assert_eq!(world.get_block(IN_FRONT), Some(&water(0)));
        assert_eq!(held(&player, 0), Some((ItemId::Bucket, 1)));

        // Released and pressed again, it does
        right_click(&mut player, &mut world, &released);
        right_click(&mut player, &mut world, &input);
        assert_eq!(world.get_block(IN_FRONT), None);
        assert_eq!(held(&player, 0), Some((ItemId::WaterBucket, 1)));
    }

    #[test]
    fn a_bucket_aimed_at_a_source_breaks_nothing_behind_it() {
        let (mut player, mut world, mut input) =
            bucket_in_front_of(&[(IN_FRONT, water(0))], stack(ItemId::Bucket, 1));
        input.inputs = [NetworkAction::LeftClick].into();
        for _ in 0..100 {
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        }
        assert_eq!(world.get_block(IN_FRONT), Some(&water(0)));
        assert_eq!(world.cracks().progress(TARGET), 0);
    }

    /// A stone wall facing +Z, 8 wide and 4 high: x in 0..=7, y in 10..=13, z = 0.
    fn gun_range() -> ChunkMap {
        // Deep enough along z for a gunner at the end of the gun's reach
        let far = PORTAL_GUN_REACH as i32 + 16;
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-8, 0, -8), IVec3::new(16, 40, far));
        world.fill_box(IVec3::new(0, 10, 0), IVec3::new(7, 13, 0), BlockId::Stone);
        world.take_changed_blocks();
        world.portals_mut().take_changed();
        world
    }

    /// A player holding the portal gun, its eyes `distance` blocks in front of the wall at
    /// `(x, y)`, looking straight at it.
    fn gunner(x: f32, y: f32, distance: f32) -> Player {
        let position = Vec3::new(x, y, 1.0 + distance);
        let camera = Transform::from_translation(position).looking_to(Vec3::NEG_Z, Vec3::Y);
        let mut player = Player::new(1, "gunner".to_string(), position, camera);
        player
            .inventory
            .inner
            .insert(0, stack(ItemId::PortalGun, 1));
        player
    }

    /// One input of `player`, pressing `buttons`, aiming as its camera does.
    fn shoot(
        player: &mut Player,
        world: &mut ChunkMap,
        buttons: &[NetworkAction],
        caller_type: CallerType,
    ) {
        let input = PlayerFrameInput {
            delta_ms: 16,
            inputs: buttons.iter().cloned().collect(),
            camera: player.camera_transform,
            ..Default::default()
        };
        simulate_player_block_interactions(player, world, &input, caller_type);
    }

    fn anchor(world: &ChunkMap, color: PortalColor) -> Option<IVec3> {
        world.portals().get(1, color).map(|portal| portal.anchor)
    }

    #[test]
    fn the_gun_shoots_blue_on_a_left_click_and_orange_on_a_right_click() {
        let mut world = gun_range();
        let mut player = gunner(1.9, 11.9, 5.0);
        shoot(
            &mut player,
            &mut world,
            &[NetworkAction::LeftClick],
            CallerType::Server,
        );
        assert_eq!(
            anchor(&world, PortalColor::Blue),
            Some(IVec3::new(1, 10, 0))
        );
        assert_eq!(anchor(&world, PortalColor::Orange), None);
        assert!(world.portals_mut().take_changed());

        let mut player = gunner(5.9, 11.9, 5.0);
        shoot(
            &mut player,
            &mut world,
            &[NetworkAction::RightClick],
            CallerType::Server,
        );
        assert_eq!(
            anchor(&world, PortalColor::Orange),
            Some(IVec3::new(5, 10, 0))
        );
        let blue = world.portals().get(1, PortalColor::Blue).unwrap();
        assert!(world.portals().twin(blue).is_some());

        // The gun neither mines the wall nor places a block in front of it
        assert!(world.take_changed_blocks().is_empty());
        assert_eq!(world.get_block(IVec3::new(5, 11, 1)), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn the_gun_shoots_once_per_press() {
        let mut world = gun_range();
        let mut player = gunner(1.9, 11.9, 5.0);
        let left = [NetworkAction::LeftClick];
        shoot(&mut player, &mut world, &left, CallerType::Server);
        world.portals_mut().remove(1, PortalColor::Blue);
        for _ in 0..20 {
            shoot(&mut player, &mut world, &left, CallerType::Server);
        }
        assert_eq!(anchor(&world, PortalColor::Blue), None);
        shoot(&mut player, &mut world, &[], CallerType::Server);
        shoot(&mut player, &mut world, &left, CallerType::Server);
        assert_eq!(
            anchor(&world, PortalColor::Blue),
            Some(IVec3::new(1, 10, 0))
        );
    }

    #[test]
    fn taking_the_gun_while_a_button_is_held_shoots_nothing() {
        let mut world = gun_range();
        let mut player = gunner(1.9, 11.9, 5.0);
        let gun = player.inventory.inner.remove(&0).unwrap();
        let left = [NetworkAction::LeftClick];
        shoot(&mut player, &mut world, &left, CallerType::Server);
        player.inventory.inner.insert(0, gun);
        shoot(&mut player, &mut world, &left, CallerType::Server);
        assert_eq!(anchor(&world, PortalColor::Blue), None);
    }

    #[test]
    fn shooting_a_colour_again_moves_its_portal() {
        let mut world = gun_range();
        let left = [NetworkAction::LeftClick];
        shoot(
            &mut gunner(1.9, 11.9, 5.0),
            &mut world,
            &left,
            CallerType::Server,
        );
        shoot(
            &mut gunner(5.9, 11.9, 5.0),
            &mut world,
            &left,
            CallerType::Server,
        );
        assert_eq!(
            anchor(&world, PortalColor::Blue),
            Some(IVec3::new(5, 10, 0))
        );
        assert_eq!(world.portals().iter().count(), 1);
    }

    #[test]
    fn the_gun_reaches_as_far_as_its_reach() {
        let left = [NetworkAction::LeftClick];
        // From the centre of the player to that of the aimed block, half a block deeper and a
        // little aside: about 0.1 block within the reach and 0.1 beyond it
        for (offset, placed) in [(-0.6, true), (-0.4, false)] {
            let distance = PORTAL_GUN_REACH + offset;
            let mut world = gun_range();
            shoot(
                &mut gunner(1.9, 11.9, distance),
                &mut world,
                &left,
                CallerType::Server,
            );
            assert_eq!(
                anchor(&world, PortalColor::Blue).is_some(),
                placed,
                "{distance}"
            );
        }
    }

    #[test]
    fn the_gun_places_portals_on_a_floor_and_a_ceiling_along_its_facing() {
        // A stone floor at y = 10 and a ceiling at y = 20, x in 0..=7, z in -6..=6
        let mut world = gun_range();
        world.fill_box(IVec3::new(0, 10, -6), IVec3::new(7, 10, 6), BlockId::Stone);
        world.fill_box(IVec3::new(0, 20, -6), IVec3::new(7, 20, 6), BlockId::Stone);
        let mut player = gunner(0.0, 0.0, 0.0);
        player.position = Vec3::new(3.5, 12.0, 3.5);
        let eyes = player.position + Vec3::Y * 0.8;
        // Looking down to the north-west, mostly north, then up to the east
        player.camera_transform =
            Transform::from_translation(eyes).looking_to(Vec3::new(-0.3, -1.0, -0.8), Vec3::Y);
        let left = [NetworkAction::LeftClick];
        shoot(&mut player, &mut world, &left, CallerType::Server);
        player.camera_transform =
            Transform::from_translation(eyes).looking_to(Vec3::new(0.3, 1.0, 0.1), Vec3::Y);
        shoot(&mut player, &mut world, &[], CallerType::Server);
        shoot(
            &mut player,
            &mut world,
            &[NetworkAction::RightClick],
            CallerType::Server,
        );

        let blue = *world.portals().get(1, PortalColor::Blue).unwrap();
        assert_eq!(
            (blue.face, blue.up),
            (FaceDirection::PlusY, FaceDirection::MinusZ)
        );
        assert!(blue.cells().all(|cell| cell.y == 10));
        let orange = *world.portals().get(1, PortalColor::Orange).unwrap();
        assert_eq!(
            (orange.face, orange.up),
            (FaceDirection::MinusY, FaceDirection::PlusX)
        );
        assert!(orange.cells().all(|cell| cell.y == 20));
        assert!(world.portals().twin(&blue).is_some());
    }

    #[test]
    fn a_shot_refused_by_the_server_sends_the_portals_again_and_a_client_does_nothing() {
        for (caller_type, sent) in [(CallerType::Server, true), (CallerType::Client, false)] {
            let mut world = gun_range();
            // The wall is too narrow there
            let mut player = gunner(7.9, 13.9, 5.0);
            world.fill_box(IVec3::new(6, 10, 0), IVec3::new(6, 13, 0), BlockId::Glass);
            world.portals_mut().take_changed();
            shoot(
                &mut player,
                &mut world,
                &[NetworkAction::LeftClick],
                caller_type,
            );
            assert!(world.portals().is_empty());
            assert_eq!(world.portals_mut().take_changed(), sent, "{caller_type:?}");
        }
    }

    /// The shots of one input of `player` pressing the left button, aiming as its camera does.
    fn shots_of(player: &mut Player, world: &mut ChunkMap) -> Vec<PortalShot> {
        let input = PlayerFrameInput {
            delta_ms: 16,
            inputs: [NetworkAction::LeftClick].into(),
            camera: player.camera_transform,
            ..Default::default()
        };
        simulate_player_block_interactions(player, world, &input, CallerType::Server).shots
    }

    #[test]
    fn a_shot_flies_from_the_eye_to_where_the_aim_meets_the_wall() {
        let mut world = gun_range();
        let mut player = gunner(1.9, 11.9, 5.0);
        player.camera_transform = player
            .camera_transform
            .looking_to(Vec3::new(0.1, -0.1, -1.0), Vec3::Y);
        let eye = player.camera_transform.translation;
        let shots = shots_of(&mut player, &mut world);
        assert_eq!(shots.len(), 1, "{shots:?}");
        let shot = shots[0];
        assert_eq!(
            (shot.from, shot.color, shot.placed),
            (eye, PortalColor::Blue, true)
        );
        // On the face of the wall, at z = 1, along the aim
        assert!(
            shot.to.distance(Vec3::new(2.4, 11.4, 1.0)) < 1e-4,
            "{:?}",
            shot.to
        );
        // Released, the button shoots nothing
        player.portal_triggers_held = [false; 2];
        assert_eq!(
            shoot_nothing(&mut player, &mut world),
            [],
            "a shot without a press"
        );
    }

    /// The shots of one input of `player` pressing nothing.
    fn shoot_nothing(player: &mut Player, world: &mut ChunkMap) -> Vec<PortalShot> {
        let input = PlayerFrameInput {
            delta_ms: 16,
            camera: player.camera_transform,
            ..Default::default()
        };
        simulate_player_block_interactions(player, world, &input, CallerType::Server).shots
    }

    #[test]
    fn a_refused_shot_flies_too_to_the_wall_or_as_far_as_the_gun_reaches() {
        // The wall is too narrow there
        let mut world = gun_range();
        world.fill_box(IVec3::new(6, 10, 0), IVec3::new(6, 13, 0), BlockId::Glass);
        let mut player = gunner(7.9, 13.9, 5.0);
        let shots = shots_of(&mut player, &mut world);
        assert_eq!(shots.len(), 1, "{shots:?}");
        assert!(!shots[0].placed);
        assert!(shots[0].to.distance(Vec3::new(7.9, 13.9, 1.0)) < 1e-4);

        // At the sky: as far as the gun reaches along the aim
        let mut player = gunner(1.9, 11.9, 5.0);
        player.camera_transform = player.camera_transform.looking_to(Vec3::Y, Vec3::Z);
        let eye = player.camera_transform.translation;
        let shots = shots_of(&mut player, &mut world);
        assert_eq!(shots.len(), 1, "{shots:?}");
        assert!(!shots[0].placed);
        assert!(shots[0].to.distance(eye + Vec3::Y * PORTAL_GUN_REACH) < 1e-4);
    }

    /// The gun's ray goes through what a player walks through, as the front of a portal lets
    /// it be: a vine on the wall, tall grass, a fern, flowers, a torch. A block that collides,
    /// leaves or a cocoa pod, stops it, and no portal goes there.
    #[test]
    fn the_gun_shoots_through_what_a_player_walks_through() {
        use crate::world::BlockDirection;
        let walk_through = [
            (IVec3::new(1, 11, 1), BlockId::Vine),
            (IVec3::new(1, 11, 2), BlockId::TallGrass),
            (IVec3::new(1, 11, 2), BlockId::Fern),
            (IVec3::new(1, 11, 3), BlockId::Poppy),
            (IVec3::new(1, 11, 3), BlockId::Dandelion),
            (IVec3::new(1, 11, 4), BlockId::Torch),
        ];
        for (cell, id) in walk_through {
            let mut world = gun_range();
            // A vine hangs on the wall behind it, north
            world.set_block(cell, BlockData::new(id, BlockDirection::Front));
            world.take_changed_blocks();
            let mut player = gunner(1.5, 11.3, 5.0);
            let shots = shots_of(&mut player, &mut world);
            assert_eq!(shots.len(), 1, "{id:?}: {shots:?}");
            assert!(shots[0].placed, "{id:?}: {shots:?}");
            assert!((shots[0].to.z - 1.0).abs() < 1e-4, "{id:?}: {shots:?}");
            assert!(anchor(&world, PortalColor::Blue).is_some(), "{id:?}");
        }
        for id in [BlockId::OakLeaves, BlockId::Glass] {
            let mut world = gun_range();
            world.set_block(
                IVec3::new(1, 11, 3),
                BlockData::new(id, BlockDirection::Front),
            );
            world.take_changed_blocks();
            let mut player = gunner(1.5, 11.3, 5.0);
            let shots = shots_of(&mut player, &mut world);
            assert!(!shots[0].placed, "{id:?}: {shots:?}");
            assert!((shots[0].to.z - 4.0).abs() < 1e-4, "{id:?}: {shots:?}");
        }
        // A cocoa pod, the one block whose box is not the whole cell, stops it at its cell
        let mut world = gun_range();
        world.set_block(
            IVec3::new(1, 11, 3),
            BlockData::new(BlockId::Cocoa, BlockDirection::Front),
        );
        world.take_changed_blocks();
        let mut player = gunner(1.5, 11.3, 5.0);
        let shots = shots_of(&mut player, &mut world);
        assert!(!shots[0].placed, "{shots:?}");
        assert!(
            shots[0].to.z > 3.0 && shots[0].to.z < 4.0 + 1e-4,
            "{shots:?}"
        );
        assert!(anchor(&world, PortalColor::Blue).is_none());
        // The hand still aims at the vine, which it breaks
        let mut world = gun_range();
        let vine = BlockData::new(BlockId::Vine, BlockDirection::Front);
        world.set_block(IVec3::new(1, 11, 1), vine);
        let player = gunner(1.5, 11.3, 2.0);
        let hit = aim(
            &world,
            &player.camera_transform,
            &player.position,
            ViewMode::FirstPerson,
            None,
        );
        assert_eq!(hit.map(|hit| hit.position), Some(IVec3::new(1, 11, 1)));
    }

    #[test]
    fn the_gun_shoots_through_the_water_sources_that_only_a_bucket_aims_at() {
        let mut world = gun_range();
        // Water sources before the wall, which a bucket would aim at
        for z in 1..=3 {
            for x in 0..=3 {
                for y in 10..=13 {
                    world.set_block(IVec3::new(x, y, z), water(0));
                }
            }
        }
        world.take_changed_blocks();
        let mut player = gunner(1.9, 11.9, 5.0);
        shoot(
            &mut player,
            &mut world,
            &[NetworkAction::RightClick],
            CallerType::Server,
        );
        assert_eq!(
            anchor(&world, PortalColor::Orange),
            Some(IVec3::new(1, 10, 0))
        );
        // Nothing poured nor taken
        assert!(world.take_changed_blocks().is_empty());
    }

    #[test]
    fn outside_its_build_zones_a_player_breaks_nothing() {
        let (mut player, mut world, input) = left_click_on(BlockId::Stone);
        player.build_zones = Some(vec![(IVec3::splat(4), IVec3::splat(8))]);
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert_eq!(world.cracks().progress(TARGET), 0);
        assert_eq!(world.take_changed_blocks(), vec![TARGET], "restated");

        let (mut player, mut world, input) = left_click_on(BlockId::Stone);
        player.build_zones = Some(vec![(TARGET, TARGET)]);
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert!(world.cracks().progress(TARGET) > 0);
    }

    /// `place_across_a_chunk_border` by a player who may build in `zones` alone.
    fn place_in_zones(zones: Vec<(IVec3, IVec3)>) -> (ChunkMap, Player) {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        let position = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(position);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(ItemId::Dirt, 1));
        player.build_zones = Some(zones);
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Client);
        (world, player)
    }

    #[test]
    fn outside_its_build_zones_a_player_places_nothing_and_keeps_its_item() {
        let (world, player) = place_in_zones(vec![]);
        assert_eq!(world.get_block(IVec3::ZERO), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);

        let (world, player) = place_in_zones(vec![(IVec3::new(-1, -1, -1), IVec3::ZERO)]);
        assert_eq!(
            world.get_block(IVec3::ZERO).map(|b| b.id),
            Some(BlockId::Dirt)
        );
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn a_right_click_with_an_item_of_a_mod_goes_to_the_mod_and_places_nothing() {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(0, 0, -1), IVec3::new(0, 0, 0));
        world.fill_box(IVec3::new(0, 0, -1), IVec3::new(0, 0, -1), BlockId::Stone);
        let position = Vec3::new(0.5, 0.5, 2.5);
        let camera = Transform::from_translation(position);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(0, stack(ItemId::Dirt, 1));
        player.scripted_items = vec![ItemId::Dirt];
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };

        let done =
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        assert_eq!(
            done.used_items,
            [UsedItem {
                item: ItemId::Dirt,
                target: Some(IVec3::new(0, 0, -1)),
                against: Some(IVec3::ZERO),
            }]
        );
        assert_eq!(world.get_block(IVec3::ZERO), None, "nothing placed");
        assert_eq!(player.inventory.inner[&0].nb, 1);
        // held, the button does not use it again
        let again =
            simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        assert!(again.used_items.is_empty());
    }
}

#[cfg(test)]
mod food_tests {
    use super::*;

    #[test]
    fn food_feeds_a_hungry_player_and_is_kept_by_a_fed_one() {
        let item = ItemId::RoastMushroom;
        for (before, after, left) in [
            (MAX_FOOD, MAX_FOOD, 2),
            (MAX_FOOD - 1, MAX_FOOD, 1),
            (3, 7, 1),
        ] {
            let camera = Transform::from_translation(Vec3::splat(0.5));
            let mut player = Player::new(1, "tester".into(), Vec3::splat(0.5), camera);
            player.food = before;
            player.saturation = 0.0;
            // The health has nothing to do with it
            player.health = 3;
            let stack = ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 2,
            };
            player.inventory.inner.insert(0, stack);
            // No block around: food is eaten whatever the player aims at
            let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
            let input = PlayerFrameInput {
                delta_ms: HIT_MS,
                inputs: [NetworkAction::RightClick].into(),
                camera,
                ..Default::default()
            };
            // Eaten once the button was held 1.6 s, and once only
            let frames_to_eat = (EAT_MS as u64).div_ceil(HIT_MS);
            for frame in 1..=frames_to_eat * 3 {
                simulate_player_block_interactions(
                    &mut player,
                    &mut world,
                    &input,
                    CallerType::Server,
                );
                if frame < frames_to_eat {
                    assert_eq!(player.food, before, "eaten after {frame} frames");
                }
            }
            assert_eq!(player.food, after);
            assert_eq!(player.health, 3);
            assert_eq!(player.inventory.inner[&0].nb, left);
            // The saturation of a mushroom, but no more than the food
            let saturation = if left == 1 {
                4.8f32.min(after as f32)
            } else {
                0.0
            };
            assert_eq!(player.saturation, saturation);
        }
    }

    fn hungry_with(item: ItemId, slot: u32) -> (Player, ChunkMap) {
        let camera = Transform::from_translation(Vec3::splat(0.5));
        let mut player = Player::new(1, "tester".into(), Vec3::splat(0.5), camera);
        player.food = 3;
        let stack = ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: 2,
        };
        player.inventory.inner.insert(slot, stack);
        let world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        (player, world)
    }

    fn hold(player: &mut Player, world: &mut ChunkMap, slot: u32, held: bool, ms: u64) {
        let input = PlayerFrameInput {
            delta_ms: ms,
            inputs: if held {
                [NetworkAction::RightClick].into()
            } else {
                Default::default()
            },
            camera: player.camera_transform,
            hotbar_slot: slot,
            ..Default::default()
        };
        simulate_player_block_interactions(player, world, &input, CallerType::Server);
    }

    #[test]
    fn letting_go_of_the_button_or_changing_the_slot_starts_the_eating_over() {
        let (mut player, mut world) = hungry_with(ItemId::Apple, 0);
        player.inventory.inner.insert(1, player.inventory.inner[&0]);
        for _ in 0..15 {
            hold(&mut player, &mut world, 0, true, 100);
        }
        assert_eq!(player.eat_ms, 1_500);
        // Released: the next press starts from nothing
        hold(&mut player, &mut world, 0, false, 100);
        assert_eq!(player.eat_ms, 0);
        for _ in 0..15 {
            hold(&mut player, &mut world, 0, true, 100);
        }
        // Another slot, of the same food: started over too
        hold(&mut player, &mut world, 1, true, 100);
        assert_eq!(player.eat_ms, 100);
        assert_eq!(player.food, 3);
        for _ in 0..15 {
            hold(&mut player, &mut world, 1, true, 100);
        }
        assert!(player.food > 3);
        assert_eq!(player.inventory.inner[&1].nb, 1);
        assert_eq!(player.eat_ms, 0);
    }

    #[test]
    fn a_fed_player_does_not_even_start_to_eat() {
        let (mut player, mut world) = hungry_with(ItemId::Apple, 0);
        player.food = MAX_FOOD;
        hold(&mut player, &mut world, 0, true, 100);
        assert_eq!(player.eat_ms, 0);
    }
}

#[cfg(test)]
mod use_tests {
    use super::*;

    const AT: IVec3 = IVec3::new(0, 0, -3);

    /// A player looking at `AT`, which holds `block`, with `item` in hand.
    fn facing_a(block: BlockId, item: Option<ItemId>) -> (Player, ChunkMap) {
        let camera = Transform::from_translation(Vec3::splat(0.5));
        let mut player = Player::new(1, "tester".into(), Vec3::splat(0.5), camera);
        if let Some(item_id) = item {
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(0, stack);
        }
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.set_block(AT, BlockData::new(block, BlockDirection::Back));
        (player, world)
    }

    fn click(player: &mut Player, world: &mut ChunkMap, action: NetworkAction) {
        let input = PlayerFrameInput {
            delta_ms: 100,
            inputs: [action].into(),
            camera: player.camera_transform,
            ..Default::default()
        };
        simulate_player_block_interactions(player, world, &input, CallerType::Server);
    }

    /// Holds the right button long enough to eat what is held (`EAT_MS`).
    fn eat_held(player: &mut Player, world: &mut ChunkMap) {
        for _ in 0..(EAT_MS as u64).div_ceil(100) {
            click(player, world, NetworkAction::RightClick);
        }
    }

    fn id(world: &ChunkMap, pos: IVec3) -> Option<BlockId> {
        world.get_block(pos).map(|block| block.id)
    }

    #[test]
    fn a_right_click_turns_the_block_into_another() {
        for (block, item, after) in [
            (BlockId::RipeBerryBush, None, BlockId::BerryBush),
            (BlockId::Grass, Some(ItemId::StoneHoe), BlockId::TilledSoil),
            (
                BlockId::FullRainCistern,
                Some(ItemId::Bucket),
                BlockId::RainCistern,
            ),
            (
                BlockId::UnlitCampfire,
                Some(ItemId::Flint),
                BlockId::Campfire,
            ),
            (BlockId::Grass, Some(ItemId::StoneAxe), BlockId::Grass),
        ] {
            let (mut player, mut world) = facing_a(block, item);
            // A campfire is low: the player looks down at it
            player
                .camera_transform
                .look_to(Vec3::new(0.0, -0.1, -1.0), Vec3::Y);
            click(&mut player, &mut world, NetworkAction::RightClick);
            assert_eq!(id(&world, AT), Some(after), "{block:?}");
        }
    }

    #[test]
    fn a_campfire_roasts_the_raw_meats_and_the_mushroom() {
        for (raw, roast) in [
            (ItemId::RawMutton, ItemId::RoastMutton),
            (ItemId::RawPork, ItemId::RoastPork),
            (ItemId::RawBeef, ItemId::RoastBeef),
            (ItemId::RawChicken, ItemId::RoastChicken),
            (ItemId::RawRabbit, ItemId::RoastRabbit),
            (ItemId::Mushroom, ItemId::RoastMushroom),
            (ItemId::Potato, ItemId::BakedPotato),
            (ItemId::RawEel, ItemId::GrilledEel),
            (ItemId::Egg, ItemId::FriedEgg),
            (ItemId::RawPie, ItemId::ApplePie),
        ] {
            let (mut player, mut world) = facing_a(BlockId::Campfire, Some(raw));
            player
                .camera_transform
                .look_to(Vec3::new(0.0, -0.1, -1.0), Vec3::Y);
            click(&mut player, &mut world, NetworkAction::RightClick);
            let held = player.inventory.inner.values().map(|stack| stack.item_id);
            assert_eq!(held.collect::<Vec<_>>(), [roast], "{raw:?}");
        }
    }

    #[test]
    fn a_carrot_or_a_potato_is_planted_on_tilled_soil_and_eaten_elsewhere() {
        for (item, sprout) in [
            (ItemId::Carrot, BlockId::CarrotSprout),
            (ItemId::Potato, BlockId::PotatoSprout),
        ] {
            // Planted in the air above the soil, whichever face is aimed at
            let (mut player, mut world) = facing_a(BlockId::TilledSoil, Some(item));
            player.food = 10;
            click(&mut player, &mut world, NetworkAction::RightClick);
            assert_eq!(id(&world, AT + IVec3::Y), Some(sprout), "{item:?}");
            assert!(player.inventory.inner.is_empty());
            assert_eq!(player.food, 10);

            // Eaten when the soil is covered, or not tilled
            for (block, above) in [
                (BlockId::TilledSoil, Some(BlockId::Stone)),
                (BlockId::Grass, None),
            ] {
                let (mut player, mut world) = facing_a(block, Some(item));
                if let Some(above) = above {
                    world.set_block(AT + IVec3::Y, BlockData::new(above, BlockDirection::Front));
                }
                player.food = 10;
                eat_held(&mut player, &mut world);
                assert_eq!(id(&world, AT + IVec3::Y), above, "{item:?} on {block:?}");
                assert!(player.inventory.inner.is_empty());
                assert!(player.food > 10, "{item:?} on {block:?}");
            }
        }
    }

    #[test]
    fn a_potion_drunk_gives_its_effect_and_leaves_its_vial() {
        use crate::players::effects::EffectKind;
        let (mut player, mut world) = facing_a(BlockId::Stone, Some(ItemId::SwiftnessPotion));
        click(&mut player, &mut world, NetworkAction::RightClick);
        assert_eq!(player.effects.level(EffectKind::Swiftness), 1);
        let held = player.inventory.inner.values().map(|stack| stack.item_id);
        assert_eq!(held.collect::<Vec<_>>(), [ItemId::GlassVial]);

        // A splash potion is thrown, never drunk
        let (mut player, mut world) = facing_a(BlockId::Stone, Some(ItemId::SplashPoisonPotion));
        click(&mut player, &mut world, NetworkAction::RightClick);
        assert!(player.effects.is_empty());
        let held = player.inventory.inner.values().map(|stack| stack.item_id);
        assert_eq!(held.collect::<Vec<_>>(), [ItemId::SplashPoisonPotion]);
    }

    #[test]
    fn a_soup_leaves_its_bowl_and_the_chowder_heals_even_a_full_player() {
        use crate::players::effects::EffectKind;
        let (mut player, mut world) = facing_a(BlockId::Stone, Some(ItemId::MushroomSoup));
        player.food = 5;
        eat_held(&mut player, &mut world);
        assert_eq!(player.food, 12);
        let held = player.inventory.inner.values().map(|stack| stack.item_id);
        assert_eq!(held.collect::<Vec<_>>(), [ItemId::Bowl]);

        let (mut player, mut world) = facing_a(BlockId::Stone, Some(ItemId::FishChowder));
        player.food = MAX_FOOD;
        eat_held(&mut player, &mut world);
        assert_eq!(player.effects.level(EffectKind::Regeneration), 2);
        let held = player.inventory.inner.values().map(|stack| stack.item_id);
        assert_eq!(held.collect::<Vec<_>>(), [ItemId::Bowl]);

        // A food that does not heal is refused to a full player
        let (mut player, mut world) = facing_a(BlockId::Stone, Some(ItemId::Stew));
        player.food = MAX_FOOD;
        click(&mut player, &mut world, NetworkAction::RightClick);
        let held = player.inventory.inner.values().map(|stack| stack.item_id);
        assert_eq!(held.collect::<Vec<_>>(), [ItemId::Stew]);
    }

    #[test]
    fn compost_grows_a_crop_by_a_stage_and_ripens_a_bush() {
        for (block, after) in [
            (BlockId::YoungRye, BlockId::RipeRye),
            (BlockId::CarrotSprout, BlockId::YoungCarrots),
            (BlockId::BerryBush, BlockId::RipeBerryBush),
        ] {
            let (mut player, mut world) = facing_a(block, Some(ItemId::Compost));
            click(&mut player, &mut world, NetworkAction::RightClick);
            assert_eq!(id(&world, AT), Some(after), "{block:?}");
            assert!(player.inventory.inner.is_empty(), "{block:?}");
        }
    }

    #[test]
    fn a_right_click_opens_and_closes_a_breaker() {
        use crate::world::power::{is_open, state as power_state};
        let (mut player, mut world) = facing_a(BlockId::Breaker, None);
        let level = |world: &ChunkMap| world.get_block(AT).unwrap().level;
        click(&mut player, &mut world, NetworkAction::RightClick);
        assert!(is_open(level(&world)));
        assert_ne!(level(&world) & power_state::MANUAL_OPEN, 0, "by hand");
        // released, then clicked again
        let released = PlayerFrameInput {
            delta_ms: 100,
            camera: player.camera_transform,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &released, CallerType::Server);
        click(&mut player, &mut world, NetworkAction::RightClick);
        assert!(!is_open(level(&world)));
    }

    #[test]
    fn both_halves_of_a_door_turn_and_break_together() {
        let (mut player, mut world) = facing_a(BlockId::Door, None);
        let top = AT + IVec3::Y;
        world.set_block(top, BlockData::new(BlockId::DoorTop, BlockDirection::Back));
        click(&mut player, &mut world, NetworkAction::RightClick);
        assert_eq!(id(&world, AT), Some(BlockId::OpenDoor));
        assert_eq!(id(&world, top), Some(BlockId::OpenDoorTop));
        // An open door lies beside the aim: shut again, it is broken
        world.set_block(AT, BlockData::new(BlockId::Door, BlockDirection::Back));
        for _ in 0..BlockId::Door.break_hits(None, 1).unwrap() {
            click(&mut player, &mut world, NetworkAction::LeftClick);
        }
        assert_eq!((id(&world, AT), id(&world, top)), (None, None));
    }

    /// Two doors side by side, hinged on their outer sides, open and shut together, each onto
    /// its own outer side.
    #[test]
    fn the_two_doors_of_a_double_door_open_and_shut_together_away_from_each_other() {
        let (mut player, mut world) = facing_a(BlockId::Door, None);
        let right = crate::world::palette::hinge_side(BlockDirection::Back, true);
        let partner = AT + right;
        let hinged_right = |id| BlockData {
            level: state::HINGE_RIGHT,
            ..BlockData::new(id, BlockDirection::Back)
        };
        world.set_block(
            AT + IVec3::Y,
            BlockData::new(BlockId::DoorTop, BlockDirection::Back),
        );
        world.set_block(partner, hinged_right(BlockId::Door));
        world.set_block(partner + IVec3::Y, hinged_right(BlockId::DoorTop));
        let doors = [AT, AT + IVec3::Y, partner, partner + IVec3::Y];

        click(&mut player, &mut world, NetworkAction::RightClick);
        let opened: Vec<_> = doors.iter().map(|&at| id(&world, at)).collect();
        assert_eq!(
            opened,
            [BlockId::OpenDoor, BlockId::OpenDoorTop]
                .repeat(2)
                .into_iter()
                .map(Some)
                .collect::<Vec<_>>()
        );
        // Each lies on the side away from the other: the hinges are mirrored
        let centre_x = |at: IVec3| {
            let block = world.get_block(at).unwrap();
            let BlockHitbox::Aabb(panel) = block.get_ray_hitbox() else {
                panic!("an open door is aimed at");
            };
            at.x as f32 + (panel.min.x + panel.max.x) / 2.0
        };
        let outward =
            |at: IVec3, away: IVec3| (centre_x(at) - (at.x as f32 + 0.5)) * away.x as f32 > 0.0;
        assert!(
            outward(AT, -right),
            "the left door swings onto its left side"
        );
        assert!(
            outward(partner, right),
            "the right door swings onto its right side"
        );
        for at in doors {
            assert_eq!(
                world.get_block(at).unwrap().door_facing(),
                Some(BlockDirection::Back)
            );
        }

        // The open door lies beside the aim: aimed at where it lies now, it shuts with the other
        let BlockHitbox::Aabb(panel) = world.get_block(AT).unwrap().get_ray_hitbox() else {
            panic!("an open door is aimed at");
        };
        let panel = AT.as_vec3() + Vec3::from((panel.min + panel.max) / 2.0);
        player.camera_transform = player.camera_transform.looking_at(panel, Vec3::Y);
        // the button released, then clicked again
        let released = PlayerFrameInput {
            delta_ms: 100,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &released, CallerType::Server);
        click(&mut player, &mut world, NetworkAction::RightClick);
        for (at, shut) in doors
            .into_iter()
            .zip([BlockId::Door, BlockId::DoorTop].repeat(2))
        {
            let half = world.get_block(at).unwrap();
            assert_eq!((half.id, half.direction), (shut, BlockDirection::Back));
        }
        assert!(world.get_block(partner).unwrap().door_hinged_right());
    }

    /// A player standing over stone at y = 0 with its feet at `feet`, looking straight down,
    /// right-clicks holding `item`: what is then in the cell on the stone, under its feet.
    fn place_under_feet(feet: f32, item: ItemId) -> Option<BlockId> {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(IVec3::new(-2, 0, -2), IVec3::new(2, 0, 2), BlockId::Stone);
        let position = Vec3::new(0.5, feet + crate::players::PLAYER_HEIGHT / 2.0, 0.5);
        let camera =
            Transform::from_translation(position + Vec3::Y * 0.8).looking_to(Vec3::NEG_Y, Vec3::Z);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        let stack = ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: 1,
        };
        player.inventory.inner.insert(0, stack);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);
        world.get_block(IVec3::Y).map(|block| block.id)
    }

    #[test]
    fn a_block_is_placed_under_the_feet_once_they_are_above_it_as_in_a_pillar_jump() {
        // standing in the cell: the block would be inside the player
        assert_eq!(place_under_feet(1.001, ItemId::Dirt), None);
        assert_eq!(place_under_feet(1.5, ItemId::Dirt), None);
        // the feet just at its top, as at the end of a jump's rise, or above it
        assert_eq!(place_under_feet(2.0, ItemId::Dirt), Some(BlockId::Dirt));
        assert_eq!(place_under_feet(2.2, ItemId::Dirt), Some(BlockId::Dirt));
    }

    #[test]
    fn a_block_is_refused_in_the_body_of_a_player_on_a_wall_and_placed_beside_it() {
        // Standing on the west face of a wall at x = 3: its body lies along x, 1.8 long
        let position = Vec3::new(3.0 - crate::players::PLAYER_HEIGHT / 2.0, 70.5, 0.5);
        let mut player = Player::new(1, "tester".to_string(), position, Transform::default());
        player.gravity = crate::gravity::Gravity::East;
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        // Where its head is, 1.8 from the wall
        assert!(block_overlaps_player(&stone, IVec3::new(1, 70, 0), &player));
        // Over it, where an upright body would be, but not this one
        assert!(!block_overlaps_player(
            &stone,
            IVec3::new(2, 71, 0),
            &player
        ));
    }

    #[test]
    fn a_block_the_player_walks_through_is_placed_where_it_stands() {
        assert_eq!(place_under_feet(1.001, ItemId::Torch), Some(BlockId::Torch));
        // a carpet is stood on: it is not placed into the feet
        assert_eq!(place_under_feet(1.001, ItemId::WhiteCarpet), None);
        // half a block high: refused while the feet are lower, placed once they are above it
        assert_eq!(place_under_feet(1.3, ItemId::OakSlab), None);
        assert_eq!(
            place_under_feet(1.5, ItemId::OakSlab),
            Some(BlockId::OakSlab)
        );
    }

    #[test]
    fn a_door_placed_on_the_right_of_a_door_is_hinged_on_its_right_both_halves() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(
            IVec3::new(-2, -1, -3),
            IVec3::new(2, -1, -3),
            BlockId::Stone,
        );
        // facing the player, who stands to the south: its right is toward -X
        let left = IVec3::new(1, 0, -3);
        world.set_block(left, BlockData::new(BlockId::Door, BlockDirection::Back));
        world.set_block(
            left + IVec3::Y,
            BlockData::new(BlockId::DoorTop, BlockDirection::Back),
        );
        let position = Vec3::new(0.5, 1.0, 1.5);
        let camera = Transform::from_translation(position + Vec3::Y * 0.7)
            .looking_at(Vec3::new(0.5, 0.0, -2.5), Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        let door = ItemStack {
            item_id: ItemId::Door,
            item_type: ItemId::Door.get_default_type(),
            nb: 1,
        };
        player.inventory.inner.insert(0, door);
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            ..Default::default()
        };
        simulate_player_block_interactions(&mut player, &mut world, &input, CallerType::Server);

        let placed = IVec3::new(0, 0, -3);
        for at in [placed, placed + IVec3::Y] {
            let half = world.get_block(at).copied().expect("a door is placed");
            assert_eq!(half.direction, BlockDirection::Back, "{at}");
            assert!(half.door_hinged_right(), "{at}");
        }
        assert!(!world.get_block(left).unwrap().door_hinged_right());
        assert_eq!(
            crate::world::palette::double_door_partner(&world, placed),
            Some(left)
        );
    }

    #[test]
    fn a_door_placed_beside_a_door_makes_a_double_door_with_it() {
        let world = |left_hinged_right| {
            let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
            world.set_block(
                AT,
                BlockData {
                    level: if left_hinged_right {
                        state::HINGE_RIGHT
                    } else {
                        0
                    },
                    ..BlockData::new(BlockId::Door, BlockDirection::Back)
                },
            );
            world
        };
        let right = crate::world::palette::hinge_side(BlockDirection::Back, true);
        let placed = |world: &ChunkMap, at, facing| {
            crate::world::palette::hinged_right_when_placed(world, at, facing)
        };
        // On the right of a door hinged on its left, facing the same way: hinged on the right
        assert!(placed(&world(false), AT + right, BlockDirection::Back));
        // Alone, on its left, facing another way or beside a door already hinged on the right:
        // hinged on the left, as any door
        assert!(!placed(&world(false), AT - right, BlockDirection::Back));
        assert!(!placed(&world(false), AT + right, BlockDirection::Front));
        assert!(!placed(&world(true), AT + right, BlockDirection::Back));
        assert!(!placed(&world(false), AT + 3 * right, BlockDirection::Back));
    }

    #[test]
    fn reaping_breaks_the_ripe_crops_around_but_not_the_green_ones() {
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        let centre = IVec3::new(5, 2, 5);
        world.fill_box(
            centre - IVec3::new(2, 0, 2),
            centre + IVec3::new(2, 0, 2),
            BlockId::RipeRye,
        );
        world.fill_box(centre + IVec3::X, centre + IVec3::X, BlockId::YoungRye);
        world.fill_box(centre + IVec3::Y, centre + IVec3::Y, BlockId::RipeCarrots);
        let reaped = reap_around(&mut world, centre, 1);
        assert_eq!(reaped.len(), 7);
        assert!(reaped
            .iter()
            .all(|broken| broken.harvested && broken.block == BlockId::RipeRye));
        assert!(world.get_block(centre).is_some());
        assert!(world.get_block(centre + IVec3::X).is_some());
        assert!(world.get_block(centre + IVec3::new(2, 0, 0)).is_some());
        assert!(world.get_block(centre + IVec3::Y).is_some());
        assert!(world.get_block(centre + IVec3::new(1, 0, 1)).is_none());
        assert!(reap_around(&mut world, centre, 0).is_empty());
    }
}

#[cfg(test)]
mod spool_tests {
    use super::*;
    use crate::world::power::{PowerLine, LINE_REACH};

    /// Stone ground under y = 0 over x in -8..64 and z in -8..=8, with a power pole at each of
    /// `poles`.
    fn world_with_poles(poles: &[IVec3]) -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(79, 15, 15));
        world.fill_box(
            IVec3::new(-8, -1, -8),
            IVec3::new(63, -1, 8),
            BlockId::Stone,
        );
        for &pole in poles {
            world.set_block(
                pole,
                BlockData::new(BlockId::PowerPole, BlockDirection::Front),
            );
        }
        world
    }

    /// A player with `spools` wire spools in its first hotbar slot.
    fn spooler(spools: u32) -> Player {
        let mut player = Player::new(1, "tester".into(), Vec3::splat(0.5), Transform::default());
        let stack = ItemStack {
            item_id: ItemId::WireSpool,
            item_type: ItemId::WireSpool.get_default_type(),
            nb: spools,
        };
        player.inventory.inner.insert(0, stack);
        player
    }

    fn spools(player: &Player) -> u32 {
        player
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == ItemId::WireSpool)
            .map(|stack| stack.nb)
            .sum()
    }

    /// The player steps beside `pole`, looks at it, and uses what it holds on it with a press of
    /// the right button of its own.
    fn use_on(player: &mut Player, world: &mut ChunkMap, pole: IVec3) -> BlockInteractions {
        let centre = pole.as_vec3() + HALF_BLOCK;
        let eye = centre + Vec3::new(0.0, 0.0, 2.5);
        player.position = eye;
        player.camera_transform = Transform::from_translation(eye).looking_at(centre, Vec3::Y);
        let input = |inputs| PlayerFrameInput {
            delta_ms: 100,
            inputs,
            camera: player.camera_transform,
            ..Default::default()
        };
        let (released, pressed) = (
            input(Default::default()),
            input([NetworkAction::RightClick].into()),
        );
        simulate_player_block_interactions(player, world, &released, CallerType::Server);
        simulate_player_block_interactions(player, world, &pressed, CallerType::Server)
    }

    fn lines(world: &ChunkMap) -> Vec<PowerLine> {
        world.power_lines().iter().copied().collect()
    }

    #[test]
    fn a_spool_strings_a_line_between_two_poles_in_reach_and_sight() {
        let a = IVec3::ZERO;
        let b = IVec3::new(LINE_REACH.floor() as i32 / 2, 0, 0);
        let mut world = world_with_poles(&[a, b]);
        let mut player = spooler(2);

        use_on(&mut player, &mut world, a);
        assert!(lines(&world).is_empty(), "one pole is half a line");
        // a line to itself is none
        use_on(&mut player, &mut world, a);
        assert!(lines(&world).is_empty());
        assert_eq!(spools(&player), 2);

        use_on(&mut player, &mut world, b);
        assert_eq!(lines(&world), vec![PowerLine::new(a, b)]);
        assert_eq!(spools(&player), 1, "a line takes a spool");
        assert_eq!(player.cable_from, None);
    }

    #[test]
    fn a_spool_used_on_two_linked_poles_takes_their_line_down_and_comes_back() {
        let a = IVec3::ZERO;
        let b = IVec3::new(LINE_REACH.floor() as i32 / 2, 0, 0);
        let mut world = world_with_poles(&[a, b]);
        let mut player = spooler(2);
        use_on(&mut player, &mut world, a);
        use_on(&mut player, &mut world, b);
        let version = world.power_lines().version();

        // the other way round: the same line
        use_on(&mut player, &mut world, b);
        let used = use_on(&mut player, &mut world, a);
        assert!(lines(&world).is_empty(), "never twice between two poles");
        assert!(world.power_lines().version() > version);
        assert_eq!(spools(&player), 2);
        assert!(used.dropped.is_empty());

        // with no room in the inventory, the spool is handed to the server to drop
        use_on(&mut player, &mut world, a);
        use_on(&mut player, &mut world, b);
        let full = |item_id: ItemId| ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb: item_id.get_max_stack(),
        };
        player.inventory.inner.insert(0, full(ItemId::WireSpool));
        for slot in 1..MAX_INVENTORY_SLOTS {
            player.inventory.inner.insert(slot, full(ItemId::Dirt));
        }
        let held = spools(&player);
        use_on(&mut player, &mut world, a);
        let used = use_on(&mut player, &mut world, b);
        assert!(lines(&world).is_empty());
        assert_eq!(spools(&player), held);
        let dropped: Vec<ItemId> = used.dropped.iter().map(|stack| stack.item_id).collect();
        assert_eq!(dropped, vec![ItemId::WireSpool]);
    }

    #[test]
    fn a_spool_used_after_its_first_pole_went_has_the_server_tell_the_lines_again() {
        let a = IVec3::ZERO;
        let b = IVec3::new(LINE_REACH.floor() as i32 / 2, 0, 0);
        let mut world = world_with_poles(&[a, b]);
        let mut player = spooler(1);
        use_on(&mut player, &mut world, a);
        world.remove_block(a);
        world.power_lines_mut().take_changed();
        // the client that saw the pole still there predicted a line
        use_on(&mut player, &mut world, b);
        assert!(lines(&world).is_empty());
        assert!(world.power_lines_mut().take_changed());
    }

    #[test]
    fn a_spool_used_on_what_is_no_pole_strings_nothing_and_keeps_its_first_pole() {
        let a = IVec3::ZERO;
        let b = IVec3::new(LINE_REACH.floor() as i32 / 2, 0, 0);
        let mut world = world_with_poles(&[a, b]);
        // off the line between the poles
        let stone = IVec3::new(4, 0, -3);
        world.set_block(stone, BlockData::new(BlockId::Stone, BlockDirection::Front));
        let mut player = spooler(1);
        use_on(&mut player, &mut world, a);
        use_on(&mut player, &mut world, stone);
        assert_eq!(player.cable_from, Some(a));
        use_on(&mut player, &mut world, b);
        assert_eq!(lines(&world), vec![PowerLine::new(a, b)]);
    }
}
