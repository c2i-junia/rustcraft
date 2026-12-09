//! What the local player is told of its accessories (`docs/design/accessories.md`, Feedback): a
//! toast for each move its accessories grant it for the first time in the session ("New move:
//! Roll — sneak just before a hard landing") and for each passive slot a harness buckle opens;
//! over the hotbar, that a buckle of a kind already used opens nothing.

use std::collections::HashSet;

use bevy::prelude::*;
use shared::players::accessories::AccessoryMove;
use shared::players::blocks::BuckleUse;
use shared::players::Player;

use crate::i18n::{accessory_move, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::assets::load_font;
use crate::ui::hud::action_bar::ModActionBar;
use crate::ui::hud::inventory::{item_name, MoveKeys};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// A harness buckle the prediction of the local player used, or saw refused.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuckleUsed(pub BuckleUse);

/// The moves the local player was granted so far in the session, told or worn at its start:
/// `None` until its inventory has come from the server.
#[derive(Debug, Default)]
pub struct KnownMoves(Option<HashSet<AccessoryMove>>);

impl KnownMoves {
    /// The moves `player` may make (`Player::may`) that it was not granted before in the
    /// session, to tell. What it wears when its inventory first holds anything came with the
    /// session: it is known without a word.
    pub fn new_moves(&mut self, player: &Player) -> Vec<AccessoryMove> {
        let granted = AccessoryMove::ALL
            .into_iter()
            .filter(|&granted| player.may(granted));
        match &mut self.0 {
            None if player.inventory.inner.is_empty() => Vec::new(),
            None => {
                self.0 = Some(granted.collect());
                Vec::new()
            }
            Some(known) => granted.filter(|&granted| known.insert(granted)).collect(),
        }
    }
}

/// What the toast of a new move says.
pub fn new_move_text(granted: AccessoryMove, key: &str) -> String {
    trf(
        "accessory.new_move",
        &[("move", &accessory_move(granted, key))],
    )
}

/// Shows a toast for each move the accessories of the local player grant it for the first time
/// in the session.
pub fn tell_new_moves(
    player: Query<(Entity, &Player), With<CurrentPlayerMarker>>,
    mut known: Local<Option<(Entity, KnownMoves)>>,
    key_map: Option<Res<KeyMap>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok((entity, player)) = player.single() else {
        return;
    };
    // The player of another session starts afresh
    if known.as_ref().is_none_or(|(of, _)| *of != entity) {
        *known = Some((entity, KnownMoves::default()));
    }
    let Some((_, known)) = known.as_mut() else {
        return;
    };
    let new = known.new_moves(player);
    if new.is_empty() {
        return;
    }
    let keys = MoveKeys::of(key_map.as_deref());
    for granted in new {
        let text = new_move_text(granted, keys.of_move(granted));
        show_toast(&mut commands, &text, ToastKind::Info, load_font(&assets));
    }
}

/// Tells the local player of the harness buckles it used: a toast for the passive slot one
/// opened, a line over the hotbar for one refused.
pub fn tell_buckles(
    mut used: MessageReader<BuckleUsed>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut action_bar: ResMut<ModActionBar>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for BuckleUsed(used) in used.read() {
        match *used {
            BuckleUse::Opened(_) => {
                let Ok(player) = player.single() else {
                    continue;
                };
                let opened = player.inventory.open_passives(false);
                let text = trf("buckle.opened", &[("n", &opened)]);
                show_toast(&mut commands, &text, ToastKind::Info, load_font(&assets));
            }
            BuckleUse::AlreadyUsed(item) => {
                action_bar.0 = Some(trf("buckle.already_used", &[("item", &item_name(item))]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::accessories::{BUCKLES, PASSIVE_SLOT_START};
    use shared::world::{ItemId, ItemStack};

    fn wear(player: &mut Player, slot: u32, item: ItemId) {
        player.inventory.inner.insert(
            slot,
            ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
    }

    #[test]
    fn a_move_is_told_the_first_time_it_is_granted_not_what_the_session_starts_with() {
        let mut known = KnownMoves::default();
        let mut player = Player::default();
        // Before its inventory comes, nothing is known
        assert!(known.new_moves(&player).is_empty());
        assert!(known.0.is_none());
        // It comes with the knee pads worn: known, not told
        wear(&mut player, PASSIVE_SLOT_START, ItemId::KneePads);
        assert!(known.new_moves(&player).is_empty());
        // The gloves put on: told once
        wear(&mut player, PASSIVE_SLOT_START + 1, ItemId::GripGloves);
        assert_eq!(known.new_moves(&player), [AccessoryMove::Mantle]);
        assert!(known.new_moves(&player).is_empty());
        // Taken off and put on again: not told again in the session
        player.inventory.inner.remove(&(PASSIVE_SLOT_START + 1));
        assert!(known.new_moves(&player).is_empty());
        wear(&mut player, PASSIVE_SLOT_START + 1, ItemId::GripGloves);
        assert!(known.new_moves(&player).is_empty());
        // In a closed slot, nothing; once a buckle opens it, told
        wear(&mut player, PASSIVE_SLOT_START + 2, ItemId::IceAxe);
        assert!(known.new_moves(&player).is_empty());
        player.inventory.buckles.push(BUCKLES[0]);
        assert_eq!(known.new_moves(&player), [AccessoryMove::Climb]);
        // Forbidden by a rule, not granted: told once the rule lets it
        wear(&mut player, PASSIVE_SLOT_START + 3, ItemId::SlideGreaves);
        player.inventory.buckles.push(BUCKLES[1]);
        player.forbidden_moves.sliding = true;
        assert!(known.new_moves(&player).is_empty());
        player.forbidden_moves.sliding = false;
        assert_eq!(known.new_moves(&player), [AccessoryMove::Slide]);
    }

    /// The bugs: a toast that tells no move (its text missing from the language, or a parameter
    /// left unfilled), or that names another key than the one the player bound the move to.
    #[test]
    fn the_toast_names_the_move_and_its_input() {
        use crate::i18n::{accessory_move, tr};
        let keys = MoveKeys::of(None);
        let other_key = "\u{2318}F13";
        for granted in AccessoryMove::ALL {
            let key = keys.of_move(granted);
            assert!(
                !key.is_empty(),
                "{granted:?} has no key in the default bindings"
            );
            let described = accessory_move(granted, key);
            assert_ne!(described, "?", "{granted:?} has no text in the language");
            let text = new_move_text(granted, key);
            assert!(
                text.contains(&described),
                "{text:?} does not tell {granted:?}"
            );
            assert_ne!(
                text, described,
                "the toast of {granted:?} does not say the move is new"
            );
            assert!(
                !text.contains('{'),
                "{text:?} has a parameter left unfilled"
            );
            // A move whose text names its input names the bound key, whichever it is
            let rebound = new_move_text(granted, other_key);
            if rebound != text {
                assert!(text.contains(key), "{text:?} does not name {key}");
                assert!(
                    rebound.contains(other_key),
                    "{rebound:?} does not name {other_key}"
                );
            }
        }
        // The moves made with a binding of their own name it
        for granted in [AccessoryMove::Roll, AccessoryMove::Grapple] {
            assert!(
                new_move_text(granted, other_key).contains(other_key),
                "the toast of {granted:?} does not name its key"
            );
        }
        assert!(tr("accessory.new_move").contains("{move}"));
    }
}
