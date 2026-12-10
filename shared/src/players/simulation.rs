use std::borrow::Cow;

use bevy::math::IVec3;

use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        blocks::{
            simulate_player_block_interactions, BlockInteractions, BrokenBlock, CallerType,
            PortalShot, SpawnedMob, UsedBlock, UsedItem,
        },
        bow::{shoot_bow, BowShot},
        ether::lay_bridge,
        fencing::Swing,
        hunger::BREAK_EXHAUSTION,
        inventory::{simulate_inventory_actions, InventoryActionOutcome},
        movement::{finish_move, start_move, MoveStart},
        spells::Glyph,
        Player,
    },
    world::{ChunkMap, ItemId, ItemStack},
};

/// What one input did that the server acts upon.
#[derive(Debug, Default, PartialEq)]
pub struct ActionsOutcome {
    /// The blocks the player broke.
    pub broken: Vec<BrokenBlock>,
    /// The mobs the player made appear with a spawn egg.
    pub spawned: Vec<SpawnedMob>,
    /// What the player filled, or put back into its inventory at a close, and had no room for,
    /// to drop.
    pub dropped: Vec<ItemStack>,
    /// What the player threw out of its inventory, to throw ahead of it.
    pub thrown: Vec<ItemStack>,
    /// What the player took out of the output of a furnace.
    pub smelted: Vec<(ItemId, u32)>,
    /// The signs the player reads, and the bedrolls it lies on.
    pub signs: Vec<IVec3>,
    pub bedrolls: Vec<IVec3>,
    /// The frames of maps the player clicked, and the slots of the empty maps it used.
    pub frames: Vec<IVec3>,
    /// The photo frames it clicked (`world::photos`).
    pub photo_frames: Vec<IVec3>,
    /// The item frames and flower pots it clicked, and the banners with patterns it placed.
    pub displays: Vec<IVec3>,
    pub banners: Vec<(IVec3, crate::world::BannerPatterns)>,
    pub drawn_maps: Vec<u32>,
    /// The saplings the player gave compost (`BlockInteractions::fertilized`).
    pub fertilized: Vec<IVec3>,
    /// What the player placed, from its hand.
    pub placed: Vec<ItemId>,
    /// The cells it placed a block in (`BlockInteractions::placed_at`).
    pub placed_at: Vec<IVec3>,
    /// How many blocks the player fell, when it landed.
    pub fallen: Option<f32>,
    /// The speed at which the player gliding hit a wall (`MovementOutcome::crashed`).
    pub crashed: Option<f32>,
    /// The ether rune cast, and the column it raised (`MovementOutcome::cast`).
    pub cast: Option<super::ether::Cast>,
    /// Whether a slam of the Anvil Heels landed (`MovementOutcome::slammed`).
    pub slammed: bool,
    /// Whether the player, thrown by a blow, teched its landing (`MovementOutcome::teched`), or
    /// splatted against a wall (`MovementOutcome::splatted`).
    pub teched: bool,
    pub splatted: bool,
    /// The blocks a plunge that landed fell (`MovementOutcome::plunged`).
    pub plunged: Option<f32>,
    /// The mover that squeezed the player (`MovementOutcome::squeezed`).
    pub squeezed: Option<crate::world::MoverId>,
    /// Where the player looked when it blew the Gust Bellows (`MovementOutcome::gusted`).
    pub gusted: Option<bevy::math::Vec3>,
    /// The shots of the portal gun.
    pub shots: Vec<PortalShot>,
    /// The `Scripted` blocks the player clicked (`BlockInteractions::used`).
    pub used: Vec<UsedBlock>,
    /// The right clicks with the items of the mods (`BlockInteractions::used_items`).
    pub used_items: Vec<UsedItem>,
    /// The arrow the player let fly.
    pub arrow: Option<BowShot>,
    /// The spell the player cast, and the glyph it learned (`spells`).
    pub spells: super::spells::SpellOutcome,
    /// The rift pearl the player threw (`world::pearl`).
    pub pearl: Option<crate::world::pearl::PearlThrow>,
    /// How much the move and the broken blocks tired the player, for the server to apply
    /// (`Player::exhaust`).
    pub exhaustion: f32,
}

/// The clicks of an input that went to what stands in front of the block aimed at (a player, a
/// creature) or that were used on a creature (`server::mob::combat::interact`): the block does
/// not get them. The rest of the input does: the bow, the shield, the fencing and the move see
/// the input as it was received, as the client's prediction simulates it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TakenClicks {
    pub left: bool,
    pub right: bool,
}

impl TakenClicks {
    /// `action` without the clicks taken, for the blocks.
    pub fn spare(self, action: &PlayerFrameInput) -> Cow<'_, PlayerFrameInput> {
        if !self.left && !self.right {
            return Cow::Borrowed(action);
        }
        let mut spared = action.clone();
        if self.left {
            spared.inputs.remove(&NetworkAction::LeftClick);
        }
        if self.right {
            spared.inputs.remove(&NetworkAction::RightClick);
        }
        Cow::Owned(spared)
    }
}

/// Applies one input of `player`. A dead player does nothing.
pub fn simulate_player_actions(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    caller_type: CallerType,
) -> ActionsOutcome {
    start_player_actions(
        player,
        world_map,
        action,
        TakenClicks::default(),
        caller_type,
    )
    .finish(player, world_map, action)
}

/// What `start_player_actions` did, which `ActionsStarted::finish` completes.
pub struct ActionsStarted {
    /// None for a dead player, who does nothing.
    done: Option<Started>,
}

struct Started {
    interactions: BlockInteractions,
    arrow: Option<BowShot>,
    learned: Option<Glyph>,
    inventory: Vec<InventoryActionOutcome>,
    start: MoveStart,
}

/// The first part of `simulate_player_actions`, up to the move: the clicks on the blocks (but
/// those `taken`), the bow, the tablet, the inventory, the slabs of an open ether bridge under
/// the feet (as in the client's prediction), then the spell and the blows of the duel
/// (`movement::start_move`). The server lands the blow of the input from where the player stands
/// (`ActionsStarted::swing`) before it finishes the input with the move.
pub fn start_player_actions(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    taken: TakenClicks,
    caller_type: CallerType,
) -> ActionsStarted {
    let spared = taken.spare(action);
    player.is_swinging = !player.is_dead() && spared.is_pressed(NetworkAction::LeftClick);
    player.hotbar_slot = action.hotbar_slot;
    if player.is_dead() {
        player.bow_draw_ms = 0;
        player.shield_ms = 0;
        return ActionsStarted { done: None };
    }
    // The clicks go to the grid of a vehicle aimed at nearer than the world (`vehicles::building`)
    let interactions = match crate::vehicles::building::aims_at_grid(player, world_map, &spared) {
        Some(frame) => crate::vehicles::building::interact_on_grid(
            player,
            world_map,
            &spared,
            frame,
            |player, grid, action| {
                simulate_player_block_interactions(player, grid, action, caller_type)
            },
        )
        .unwrap_or_default(),
        None => simulate_player_block_interactions(player, world_map, &spared, caller_type),
    };
    let arrow = shoot_bow(player, action);
    let learned = super::spells::read_tablet(player, &spared);
    let inventory = simulate_inventory_actions(player, world_map, action, caller_type);
    lay_bridge(player, world_map, action);
    let start = start_move(player, world_map, action);
    ActionsStarted {
        done: Some(Started {
            interactions,
            arrow,
            learned,
            inventory,
            start,
        }),
    }
}

impl ActionsStarted {
    /// The blow struck in this input under crossing blades (`MovementOutcome::swing`).
    pub fn swing(&self) -> Option<Swing> {
        self.done.as_ref().and_then(|done| done.start.swing)
    }

    /// The move of the input (`movement::finish_move`), and what the whole input did.
    pub fn finish(
        self,
        player: &mut Player,
        world_map: &mut ChunkMap,
        action: &PlayerFrameInput,
    ) -> ActionsOutcome {
        let Some(Started {
            interactions,
            arrow,
            learned,
            inventory,
            start,
        }) = self.done
        else {
            return ActionsOutcome::default();
        };
        let movement = finish_move(player, world_map, action, start);
        // A held blow charging is no swing of the arm (`fencing`)
        player.is_swinging &= !player.fencing.charging();
        let exhaustion = movement.exhaustion + interactions.broken.len() as f32 * BREAK_EXHAUSTION;
        ActionsOutcome {
            broken: interactions.broken,
            spawned: interactions.spawned,
            dropped: interactions
                .dropped
                .into_iter()
                .chain(inventory.iter().flat_map(|o| o.dropped.iter().copied()))
                .collect(),
            signs: interactions.signs,
            bedrolls: interactions.bedrolls,
            frames: interactions.frames,
            photo_frames: interactions.photo_frames,
            displays: interactions.displays,
            banners: interactions.banners,
            drawn_maps: interactions.drawn_maps,
            fertilized: interactions.fertilized,
            placed: interactions.placed,
            placed_at: interactions.placed_at,
            thrown: inventory
                .iter()
                .filter_map(|outcome| outcome.thrown)
                .collect(),
            smelted: inventory.iter().filter_map(|o| o.smelted).collect(),
            fallen: movement.fallen,
            crashed: movement.crashed,
            cast: movement.cast,
            slammed: movement.slammed,
            squeezed: movement.squeezed,
            teched: movement.teched,
            splatted: movement.splatted,
            plunged: movement.plunged,
            gusted: movement.gusted,
            shots: interactions.shots,
            used: interactions.used,
            used_items: interactions.used_items,
            arrow,
            spells: super::spells::SpellOutcome {
                cast: movement.spell,
                learned,
            },
            pearl: interactions.pearl,
            exhaustion,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::inventory::InventoryAction;
    use bevy::prelude::{Transform, Vec3};

    #[test]
    fn what_a_player_throws_is_in_the_outcome_apart_from_what_it_had_no_room_for() {
        let dirt = |nb| ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb,
        };
        let mut player = Player::new(1, "tester".into(), Vec3::ZERO, Transform::default());
        player.inventory.inner.insert(0, dirt(5));
        let input = PlayerFrameInput {
            inventory_actions: vec![
                InventoryAction::DropSlot {
                    slot: 0,
                    all: false,
                },
                InventoryAction::DropSlot { slot: 0, all: true },
            ],
            ..Default::default()
        };

        let outcome = simulate_player_actions(
            &mut player,
            &mut ChunkMap::default(),
            &input,
            CallerType::Server,
        );

        assert_eq!(outcome.thrown, [dirt(1), dirt(4)]);
        assert!(outcome.dropped.is_empty());
        assert!(player.inventory.inner.is_empty());
    }

    #[test]
    fn a_rift_pearl_is_thrown_used_up_and_waits_for_its_cooldown() {
        use crate::world::pearl::PEARL_SPEED;
        let mut player = Player::new(1, "thrower".into(), Vec3::ZERO, Transform::default());
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::RiftPearl,
                item_type: ItemId::RiftPearl.get_default_type(),
                nb: 2,
            },
        );
        let mut world = ChunkMap::default();
        let press = |player: &mut Player, world: &mut ChunkMap, pressed: bool, ms: u64| {
            let input = PlayerFrameInput {
                delta_ms: ms,
                inputs: if pressed {
                    [NetworkAction::RightClick].into()
                } else {
                    Default::default()
                },
                ..Default::default()
            };
            simulate_player_actions(player, world, &input, CallerType::Server).pearl
        };
        let thrown = press(&mut player, &mut world, true, 16).expect("thrown");
        assert!((thrown.velocity().length() - PEARL_SPEED).abs() < 1e-3);
        assert_eq!(player.inventory.inner[&0].nb, 1);
        // Held, it throws no other; pressed again within the cooldown, neither
        assert_eq!(press(&mut player, &mut world, true, 16), None);
        assert_eq!(press(&mut player, &mut world, false, 16), None);
        assert_eq!(press(&mut player, &mut world, true, 16), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
        for _ in 0..12 {
            press(&mut player, &mut world, false, 100);
        }
        assert!(press(&mut player, &mut world, true, 16).is_some());
        assert!(player.inventory.inner.is_empty(), "both are used up");
        // A rule of the world forbids them
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::RiftPearl,
                item_type: ItemId::RiftPearl.get_default_type(),
                nb: 1,
            },
        );
        player.pearl_wait_ms = 0;
        player.forbidden_moves.rift_pearls = true;
        press(&mut player, &mut world, false, 16);
        assert_eq!(press(&mut player, &mut world, true, 16), None);
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    /// The server simulates an input with all of `simulate_player_actions`, the client's
    /// prediction with the move alone (`movement::simulate_player_movement`): the clicks leave
    /// the same movement state on both, the blows and the guard of the fencing, stepped at the
    /// same point of the input, and the right button kept for the tablets among it.
    #[test]
    fn the_clicks_leave_the_same_state_on_the_server_and_in_the_prediction() {
        use NetworkAction::{LeftClick, RightClick};
        let mut server = Player::new(1, "fencer".into(), Vec3::ZERO, Transform::default());
        server.combat = crate::world::CombatStyle::Crossed;
        server.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::IronSword,
                item_type: ItemId::IronSword.get_default_type(),
                nb: 1,
            },
        );
        let mut client = server.clone();
        let mut world = ChunkMap::default();
        let clicks: [&[NetworkAction]; 9] = [
            &[LeftClick],
            &[],
            &[RightClick],
            &[RightClick],
            &[],
            &[LeftClick, RightClick],
            &[LeftClick],
            &[LeftClick],
            &[],
        ];
        for (i, pressed) in clicks.into_iter().enumerate() {
            let input = PlayerFrameInput {
                delta_ms: 50,
                inputs: pressed.iter().cloned().collect(),
                ..Default::default()
            };
            simulate_player_actions(&mut server, &mut world, &input, CallerType::Server);
            crate::players::movement::simulate_player_movement(&mut client, &world, &input);
            assert_eq!(
                client.movement_state(),
                server.movement_state(),
                "after the input {i}"
            );
            assert_eq!(server.spellbook.right_held, pressed.contains(&RightClick));
        }
    }

    #[test]
    fn a_broken_block_tires_the_player() {
        use crate::messages::NetworkAction;
        use crate::world::BlockId;
        let target = IVec3::new(0, 0, -3);
        let camera = Transform::from_translation(Vec3::splat(0.5));
        let mut player = Player::new(1, "miner".into(), Vec3::splat(0.5), camera);
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        world.fill_box(target, target, BlockId::Dandelion);
        let input = PlayerFrameInput {
            delta_ms: crate::players::blocks::HIT_MS,
            inputs: [NetworkAction::LeftClick].into(),
            camera,
            ..Default::default()
        };
        let mut tired = 0.0;
        while world.get_block(target).is_some() {
            tired += simulate_player_actions(&mut player, &mut world, &input, CallerType::Server)
                .exhaustion;
        }
        assert_eq!(tired, BREAK_EXHAUSTION);
    }

    /// Jumping while holding the right button with a block, looking straight down, places the
    /// block under the feet once they are above it, and the player lands on it: pillar jumping.
    #[test]
    fn a_player_jumping_places_a_block_under_its_feet() {
        use crate::players::constants::EYE_HEIGHT;
        use crate::world::BlockId;
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 48, -16), IVec3::new(15, 95, 15));
        world.fill_box(IVec3::new(-8, 60, -8), IVec3::new(8, 63, 8), BlockId::Stone);
        let mut player = Player::new(
            1,
            "tester".into(),
            Vec3::new(0.5, 64.0 + crate::players::PLAYER_HEIGHT / 2.0, 0.5),
            Transform::default(),
        );
        player.on_ground = true;
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::Dirt,
                item_type: ItemId::Dirt.get_default_type(),
                nb: 5,
            },
        );
        for _ in 0..120 {
            let eye = player.position + Vec3::Y * EYE_HEIGHT;
            let input = PlayerFrameInput {
                delta_ms: 16,
                inputs: [NetworkAction::JumpOrFlyUp, NetworkAction::RightClick].into(),
                camera: Transform::from_translation(eye).looking_to(Vec3::NEG_Y, Vec3::Z),
                ..Default::default()
            };
            simulate_player_actions(&mut player, &mut world, &input, CallerType::Server);
        }
        assert_eq!(
            world.get_block(IVec3::new(0, 64, 0)).map(|b| b.id),
            Some(BlockId::Dirt)
        );
        let feet = player.position.y - player.height / 2.0;
        assert!(feet >= 65.0 - 1e-3, "the player is at {feet}");
    }
}
