use bevy::math::IVec3;

use crate::{
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        blocks::{
            simulate_player_block_interactions, BrokenBlock, CallerType, PortalShot, SpawnedMob,
            UsedBlock, UsedItem,
        },
        bow::{shoot_bow, BowShot},
        ether::lay_bridge,
        hunger::BREAK_EXHAUSTION,
        inventory::simulate_inventory_actions,
        movement::simulate_player_movement,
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

/// Applies one input of `player`. A dead player does nothing.
pub fn simulate_player_actions(
    player: &mut Player,
    world_map: &mut ChunkMap,
    action: &PlayerFrameInput,
    caller_type: CallerType,
) -> ActionsOutcome {
    player.is_swinging = !player.is_dead() && action.is_pressed(NetworkAction::LeftClick);
    player.hotbar_slot = action.hotbar_slot;
    if player.is_dead() {
        player.bow_draw_ms = 0;
        player.shield_ms = 0;
        player.fencing_stepped = false;
        return ActionsOutcome::default();
    }
    let interactions = simulate_player_block_interactions(player, world_map, action, caller_type);
    let arrow = shoot_bow(player, action);
    let learned = super::spells::read_tablet(player, action);
    let inventory = simulate_inventory_actions(player, world_map, action, caller_type);
    // The slabs of an open ether bridge are under the feet before the move, as in the client's
    // prediction
    lay_bridge(player, world_map, action);
    let movement = simulate_player_movement(player, world_map, action);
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
