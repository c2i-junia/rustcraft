//! The furniture on the server (`shared::world::decor`): what the item frames and the flower
//! pots show, the patterns of the banners and the text of the signs, kept in `places.ron` and
//! sent to every player who joins, and to all again when one changes (`decor_system`).
//!
//! A click on an empty frame puts one of the item held in it, and on a frame that shows one turns
//! it by an eighth. A click on an empty pot with a plant plants one, and on a pot that holds one
//! takes it back. A frame or a pot broken drops what it shows; a banner broken drops itself with
//! its patterns.

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;
use shared::players::blocks::BrokenBlock;
use shared::world::{
    global_block_to_chunk_pos, DecorKind, Decorations, DroppedItem, ItemStack, ItemType, Shown,
};

use super::data::ServerWorldMap;
use super::home::{sign_lines, Places};
use crate::init::ServerLobby;
use crate::network::extensions::SendGameMessageExtension;

/// The eighths of a turn an item frame goes round in.
const FRAME_TURNS: u8 = 8;

/// The banner `broken` drops with its patterns, which leave the places, if it had some and was
/// harvested.
pub fn broken_banner(places: &mut Places, broken: &BrokenBlock) -> Option<DroppedItem> {
    let decor = broken
        .block
        .decor()
        .filter(|d| d.kind == DecorKind::Banner)?;
    let patterns = places.banners.remove(&broken.position)?;
    if !broken.harvested {
        return None;
    }
    let stack = ItemStack {
        item_id: decor.item,
        item_type: ItemType::Banner { patterns },
        nb: 1,
    };
    let centre = broken.position.as_vec3() + Vec3::splat(0.5);
    Some(DroppedItem::new(stack, centre, Vec3::Y * 2.0))
}

/// A stack of one plain `item`.
fn one(item: shared::world::ItemId) -> ItemStack {
    ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    }
}

/// Puts the items held in the frames and the pots clicked or takes the plants back, turns the
/// items framed, drops what the frames and pots broken showed, and sends the decorations to
/// whoever has not had them as they are.
pub fn decor_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
) {
    let world_map = world_map.as_mut();
    let mut changed = std::mem::take(&mut world_map.home.decorations_changed);

    for (id, at) in std::mem::take(&mut world_map.home.displayed) {
        let kind = world_map
            .chunks
            .get_block(at)
            .and_then(|b| b.id.decor_kind());
        let Some(player) = world_map.players.get_mut(&id) else {
            continue;
        };
        let slot = player.hotbar_slot;
        let held = player.inventory.inner.get(&slot).copied();
        let displays = &mut world_map.places.displays;
        match kind {
            Some(DecorKind::ItemFrame) => {
                if let Some(shown) = displays.get_mut(&at) {
                    shown.turn = (shown.turn + 1) % FRAME_TURNS;
                    changed = true;
                } else if let Some(stack) =
                    held.filter(|stack| stack.item_type == stack.item_id.get_default_type())
                {
                    // only a plain item: a frame keeps no wear, enchantment or map
                    player.inventory.remove_item_from_stack(slot, 1);
                    displays.insert(
                        at,
                        Shown {
                            item: stack.item_id,
                            turn: 0,
                        },
                    );
                    changed = true;
                }
            }
            Some(DecorKind::FlowerPot) => {
                if let Some(shown) = displays.remove(&at) {
                    let left = player.inventory.add_item_to_inventory(one(shown.item));
                    if left > 0 {
                        let centre = at.as_vec3() + Vec3::new(0.5, 0.6, 0.5);
                        world_map.dropped_items.spawn(DroppedItem::new(
                            one(shown.item),
                            centre,
                            Vec3::Y * 2.0,
                        ));
                    }
                    changed = true;
                } else if let Some(stack) = held.filter(|stack| stack.item_id.fits_flower_pot()) {
                    player.inventory.remove_item_from_stack(slot, 1);
                    displays.insert(
                        at,
                        Shown {
                            item: stack.item_id,
                            turn: 0,
                        },
                    );
                    changed = true;
                }
            }
            _ => {}
        }
    }

    // A frame or a pot broken drops what it showed; a banner gone takes its patterns with it
    let chunks = &world_map.chunks;
    let gone_from = |at: IVec3, kinds: &[DecorKind]| {
        chunks.is_chunk_loaded(global_block_to_chunk_pos(&at))
            && !chunks
                .get_block(at)
                .and_then(|b| b.id.decor_kind())
                .is_some_and(|kind| kinds.contains(&kind))
    };
    let broken: Vec<IVec3> = world_map
        .places
        .displays
        .keys()
        .copied()
        .filter(|&at| gone_from(at, &[DecorKind::ItemFrame, DecorKind::FlowerPot]))
        .collect();
    let faded: Vec<IVec3> = world_map
        .places
        .banners
        .keys()
        .copied()
        .filter(|&at| gone_from(at, &[DecorKind::Banner]))
        .collect();
    for at in broken {
        if let Some(shown) = world_map.places.displays.remove(&at) {
            let centre = at.as_vec3() + Vec3::splat(0.5);
            world_map
                .dropped_items
                .spawn(DroppedItem::new(one(shown.item), centre, Vec3::Y * 2.0));
            changed = true;
        }
    }
    for at in faded {
        world_map.places.banners.remove(&at);
        changed = true;
    }

    let home = &mut world_map.home;
    if changed {
        world_map.places.save(world_map.saved.as_deref());
        home.sent_decorations.clear();
    }
    home.sent_decorations
        .retain(|id| lobby.players.contains_key(id));
    let unsent: Vec<_> = lobby
        .players
        .keys()
        .copied()
        .filter(|id| !home.sent_decorations.contains(id))
        .collect();
    if unsent.is_empty() {
        return;
    }
    let decorations = decorations_of(&world_map.places);
    for id in unsent {
        home.sent_decorations.insert(id);
        server.send_game_message(id, ServerToClientMessage::Decorations(decorations.clone()));
    }
}

/// What the frames, the pots, the banners and the signs of `places` show, as the players are
/// sent it: a sign's text in the lines it is drawn in, a text of `/sign` wrapped between its
/// words.
pub fn decorations_of(places: &Places) -> Decorations {
    Decorations {
        displays: places
            .displays
            .iter()
            .map(|(&at, &shown)| (at, shown))
            .collect(),
        banners: places
            .banners
            .iter()
            .map(|(&at, &patterns)| (at, patterns))
            .collect(),
        signs: places
            .signs
            .iter()
            .map(|(&at, text)| (at, sign_lines(text)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::{LobbyPlayer, ServerTime};
    use crate::world::home::{home_system, write_sign_lines};
    use bevy::ecs::system::RunSystemOnce;
    use bevy_renet::renet::ConnectionConfig;
    use shared::messages::{PlayerId, SIGN_LINES};
    use shared::players::Player;
    use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

    /// Where the sign of the tests stands.
    const SIGN_AT: IVec3 = IVec3::new(2, 1, 2);

    /// A world with a sign at `SIGN_AT` and the players `ids` beside it, in the lobby.
    fn square(ids: &[PlayerId]) -> World {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
            ..Default::default()
        };
        world_map
            .chunks
            .set_block(SIGN_AT, BlockData::new(BlockId::Sign, BlockDirection::Back));
        let mut lobby = ServerLobby::default();
        for &id in ids {
            let name = format!("reader {id}");
            let at = SIGN_AT.as_vec3() + Vec3::new(0.5, 0.0, 2.5);
            world_map
                .players
                .insert(id, Player::new(id, name.clone(), at, Transform::default()));
            lobby.players.insert(id, LobbyPlayer::new(name));
        }
        // The blocks set to build the square are not news
        world_map.chunks.take_changed_blocks();
        let mut world = World::new();
        world.insert_resource(world_map);
        world.insert_resource(lobby);
        world.insert_resource(ServerTime(1));
        world.insert_resource(RenetServer::new(ConnectionConfig::default()));
        world
    }

    fn lines(text: [&str; SIGN_LINES]) -> [String; SIGN_LINES] {
        text.map(str::to_string)
    }

    fn signs_sent(world: &World) -> Vec<(IVec3, [String; SIGN_LINES])> {
        decorations_of(&world.resource::<ServerWorldMap>().places).signs
    }

    /// Whether every player of `ids` was sent the decorations as they are.
    fn all_sent(world: &World, ids: &[PlayerId]) -> bool {
        let home = &world.resource::<ServerWorldMap>().home;
        !home.decorations_changed && ids.iter().all(|id| home.sent_decorations.contains(id))
    }

    #[test]
    fn a_sign_written_in_the_editor_is_sent_to_every_player() {
        let mut world = square(&[1, 2]);
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1, 2]));

        let written = lines(["To the", "mine", "", ""]);
        write_sign_lines(
            &mut world.resource_mut::<ServerWorldMap>(),
            1,
            SIGN_AT,
            written.clone(),
        );
        assert!(world.resource::<ServerWorldMap>().home.decorations_changed);
        assert_eq!(signs_sent(&world), [(SIGN_AT, written)]);
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1, 2]));

        // emptied, it is sent blank: no line of it is left
        write_sign_lines(
            &mut world.resource_mut::<ServerWorldMap>(),
            2,
            SIGN_AT,
            Default::default(),
        );
        assert!(world.resource::<ServerWorldMap>().home.decorations_changed);
        assert!(signs_sent(&world).is_empty());
    }

    #[test]
    fn the_signs_of_the_places_saved_are_sent_to_a_player_who_joins_wrapped() {
        let mut world = square(&[1]);
        // as `places.ron` kept it, from `/sign`
        let text = "The way to the mine goes down past the old well";
        world
            .resource_mut::<ServerWorldMap>()
            .places
            .signs
            .insert(SIGN_AT, text.to_string());
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1]));

        world
            .resource_mut::<ServerLobby>()
            .players
            .insert(3, LobbyPlayer::new("late".into()));
        assert!(!all_sent(&world, &[1, 3]));
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1, 3]));
        assert_eq!(
            signs_sent(&world),
            [(SIGN_AT, sign_lines(text))],
            "wrapped as the editor shows it"
        );
        assert_eq!(signs_sent(&world)[0].1[0], "The way to the mine goes down");
    }

    #[test]
    fn a_sign_broken_loses_its_text_and_every_player_is_told() {
        let mut world = square(&[1, 2]);
        write_sign_lines(
            &mut world.resource_mut::<ServerWorldMap>(),
            1,
            SIGN_AT,
            lines(["Keep out", "", "", ""]),
        );
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1, 2]));

        world
            .resource_mut::<ServerWorldMap>()
            .chunks
            .remove_block(SIGN_AT);
        world.run_system_once(home_system).unwrap();
        let world_map = world.resource::<ServerWorldMap>();
        assert!(!world_map.places.signs.contains_key(&SIGN_AT));
        assert!(world_map.home.decorations_changed);
        world.run_system_once(decor_system).unwrap();
        assert!(all_sent(&world, &[1, 2]));
        assert!(signs_sent(&world).is_empty());
    }

    #[test]
    fn a_sign_replaced_by_another_block_loses_its_text() {
        let mut world = square(&[1]);
        write_sign_lines(
            &mut world.resource_mut::<ServerWorldMap>(),
            1,
            SIGN_AT,
            lines(["Shop", "", "", ""]),
        );
        world.run_system_once(decor_system).unwrap();
        world.resource_mut::<ServerWorldMap>().chunks.set_block(
            SIGN_AT,
            BlockData::new(BlockId::Dirt, BlockDirection::Front),
        );
        world.run_system_once(home_system).unwrap();
        assert!(signs_sent(&world).is_empty());
        assert!(world.resource::<ServerWorldMap>().home.decorations_changed);
    }

    #[test]
    fn a_change_elsewhere_does_not_resend_the_decorations() {
        let mut world = square(&[1]);
        world.run_system_once(decor_system).unwrap();
        world.resource_mut::<ServerWorldMap>().chunks.set_block(
            IVec3::new(5, 1, 5),
            BlockData::new(BlockId::Dirt, BlockDirection::Front),
        );
        world.run_system_once(home_system).unwrap();
        assert!(!world.resource::<ServerWorldMap>().home.decorations_changed);
    }
}
