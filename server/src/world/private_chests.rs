//! The chests that are not everyone's. An ender chest (`BlockId::EnderChest`) opens its user's
//! own chest, the same from every ender chest of the world: its contents are kept by player
//! (`ServerWorldMap::ender_chests`) and lent to the map of the chunks under `ENDER_CHEST_PACK`
//! while the server simulates the inputs of a player who opens it or has it open, near an ender
//! chest, as the pack of a donkey is (`mob::pack`). A mod may keep a chest for a team
//! (`world.set-chest-team`, `ServerWorldMap::chest_teams`): a player of another team, or of
//! none, does not open it. Neither is saved: they last while the server runs, as the rounds of a
//! game do.

use std::borrow::Cow;

use bevy::math::{IVec3, Vec3};
use bevy::platform::collections::HashMap;
use shared::{
    messages::{PlayerFrameInput, PlayerId},
    players::{blocks::INTERACTION_DISTANCE, inventory::InventoryAction, Player},
    world::{BlockId, ChunkMap, Container, ENDER_CHEST_PACK},
};

use crate::mob::combat::Duels;

/// The most chests the mods keep for teams at once: the others are not kept.
pub const MOST_TEAM_CHESTS: usize = 256;

/// Whether an ender chest stands within the reach of a player whose centre is at `position`.
pub fn ender_chest_in_reach(chunks: &ChunkMap, position: Vec3) -> bool {
    let reach = INTERACTION_DISTANCE.ceil() as i32;
    let centre = position.floor().as_ivec3();
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                let pos = centre + IVec3::new(x, y, z);
                if (pos.as_vec3() + Vec3::splat(0.5)).distance(position) <= INTERACTION_DISTANCE
                    && chunks
                        .get_block(pos)
                        .is_some_and(|block| block.id == BlockId::EnderChest)
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Lends `player` its ender chest under `ENDER_CHEST_PACK`, when `input` opens it or it has it
/// open, and an ender chest is within its reach. Whether it was lent, to `take_back_ender`.
pub fn lend_ender(
    player: &Player,
    input: &PlayerFrameInput,
    ender_chests: &HashMap<PlayerId, Container>,
    chunks: &mut ChunkMap,
) -> bool {
    let opens = input
        .inventory_actions
        .contains(&InventoryAction::OpenPack(ENDER_CHEST_PACK));
    if !opens && player.inventory.open_pack != Some(ENDER_CHEST_PACK) {
        return false;
    }
    if !ender_chest_in_reach(chunks, player.position) {
        return false;
    }
    let contents = ender_chests.get(&player.id).cloned().unwrap_or_default();
    chunks.packs.insert(ENDER_CHEST_PACK, contents);
    true
}

/// Takes back from `chunks` the ender chest lent to `player`, with what it put in or took.
pub fn take_back_ender(
    lent: bool,
    player: PlayerId,
    ender_chests: &mut HashMap<PlayerId, Container>,
    chunks: &mut ChunkMap,
) {
    if !lent {
        return;
    }
    if let Some(contents) = chunks.packs.remove(&ENDER_CHEST_PACK) {
        ender_chests.insert(player, contents);
    }
}

/// `input` without the opening of a chest kept for a team `player` is not of; the chest it
/// opens otherwise gets its contents, empty, if the map holds none yet (a chest a mod laid).
pub fn guard_chests<'a>(
    player: &Player,
    input: &'a PlayerFrameInput,
    duels: &Duels,
    chest_teams: &HashMap<IVec3, String>,
    chunks: &mut ChunkMap,
) -> Cow<'a, PlayerFrameInput> {
    let refused = |pos: &IVec3| {
        chest_teams
            .get(pos)
            .is_some_and(|team| duels.team(player.id) != Some(team.as_str()))
    };
    let mut input = Cow::Borrowed(input);
    if input
        .inventory_actions
        .iter()
        .any(|action| matches!(action, InventoryAction::OpenChest(pos) if refused(pos)))
    {
        input
            .to_mut()
            .inventory_actions
            .retain(|action| !matches!(action, InventoryAction::OpenChest(pos) if refused(pos)));
    }
    for action in &input.inventory_actions {
        if let InventoryAction::OpenChest(pos) = *action {
            let holds = chunks
                .get_block(pos)
                .is_some_and(|block| block.id.is_container());
            if holds && chunks.container(pos).is_none() {
                chunks.insert_container(pos, Container::default());
                // a change, so that its opener is sent it
                chunks.container_mut(pos);
            }
        }
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, ItemId, ItemStack};

    fn world_with(block: BlockId, at: IVec3) -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 15, 31));
        chunks.set_block(at, BlockData::new(block, BlockDirection::Front));
        chunks
    }

    fn player(id: PlayerId, position: Vec3) -> Player {
        Player {
            id,
            position,
            ..Default::default()
        }
    }

    fn opening(action: InventoryAction) -> PlayerFrameInput {
        PlayerFrameInput {
            inventory_actions: vec![action],
            ..Default::default()
        }
    }

    #[test]
    fn an_ender_chest_lends_each_player_its_own_contents_from_any_ender_chest() {
        let at = IVec3::new(2, 0, 2);
        let mut chunks = world_with(BlockId::EnderChest, at);
        let mut ender_chests = HashMap::default();
        let ann = player(1, Vec3::new(2.5, 1.0, 4.5));
        let bob = player(2, Vec3::new(2.5, 1.0, 4.5));
        let open = opening(InventoryAction::OpenPack(ENDER_CHEST_PACK));

        // Ann puts a diamond in hers
        assert!(lend_ender(&ann, &open, &ender_chests, &mut chunks));
        chunks.packs.get_mut(&ENDER_CHEST_PACK).unwrap().slots[0] = Some(ItemStack {
            item_id: ItemId::Diamond,
            item_type: ItemId::Diamond.get_default_type(),
            nb: 1,
        });
        take_back_ender(true, ann.id, &mut ender_chests, &mut chunks);
        assert!(chunks.packs.is_empty(), "taken back");

        // Bob, at the same ender chest, finds his own, empty
        assert!(lend_ender(&bob, &open, &ender_chests, &mut chunks));
        assert!(chunks.packs[&ENDER_CHEST_PACK].is_empty(), "not Ann's");
        take_back_ender(true, bob.id, &mut ender_chests, &mut chunks);

        // Ann finds her diamond at another ender chest, far from the first
        let other = IVec3::new(-20, 0, -20);
        chunks.set_block(
            other,
            BlockData::new(BlockId::EnderChest, BlockDirection::Front),
        );
        let far = player(1, Vec3::new(-19.5, 1.0, -17.5));
        assert!(lend_ender(&far, &open, &ender_chests, &mut chunks));
        assert!(!chunks.packs[&ENDER_CHEST_PACK].is_empty(), "her diamond");
        take_back_ender(true, far.id, &mut ender_chests, &mut chunks);

        // nowhere near an ender chest, nothing is lent
        let away = player(1, Vec3::new(10.5, 1.0, 10.5));
        assert!(!lend_ender(&away, &open, &ender_chests, &mut chunks));
        assert!(chunks.packs.is_empty());
    }

    #[test]
    fn a_chest_kept_for_a_team_opens_for_its_players_only_and_a_chest_laid_opens() {
        let at = IVec3::new(1, 0, 1);
        let mut chunks = world_with(BlockId::Chest, at);
        let mut duels = Duels::default();
        duels.set_team(1, Some("ember".into()));
        duels.set_team(2, Some("frost".into()));
        let mut chest_teams = HashMap::default();
        chest_teams.insert(at, "ember".to_string());
        let open = opening(InventoryAction::OpenChest(at));
        let near = Vec3::new(1.5, 1.0, 3.0);

        let foe = guard_chests(&player(2, near), &open, &duels, &chest_teams, &mut chunks);
        assert!(foe.inventory_actions.is_empty(), "refused to another team");
        let alone = guard_chests(&player(3, near), &open, &duels, &chest_teams, &mut chunks);
        assert!(alone.inventory_actions.is_empty(), "refused to no team");
        assert!(chunks.container(at).is_none(), "not made for a refusal");

        let mate = guard_chests(&player(1, near), &open, &duels, &chest_teams, &mut chunks);
        assert_eq!(
            mate.inventory_actions, open.inventory_actions,
            "its team opens it"
        );
        assert!(
            chunks.container(at).is_some(),
            "the chest laid holds an empty chest"
        );

        // a chest kept for no team opens for anyone
        chest_teams.clear();
        let anyone = guard_chests(&player(2, near), &open, &duels, &chest_teams, &mut chunks);
        assert_eq!(anyone.inventory_actions, open.inventory_actions);
    }
}
