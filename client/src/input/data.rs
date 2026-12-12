use crate::i18n::tr;
use bevy::prelude::Component;
use serde::{Deserialize, Serialize};

#[derive(
    Eq, Hash, PartialEq, Component, Debug, Clone, Copy, Serialize, Deserialize, PartialOrd, Ord,
)]
pub enum GameAction {
    MoveForward,
    MoveBackward,
    MoveLeft,
    MoveRight,
    Jump,
    Sprint,
    Escape,
    ToggleFps,
    CycleFpsCounter,
    ToggleViewMode,
    ToggleChunkDebugMode,
    ToggleFlyMode,
    FlyUp,
    FlyDown,
    ToggleBlockWireframeDebugMode,
    ToggleRaycastDebugMode,
    ToggleInventory,
    OpenChat,
    RenderDistanceMinus,
    RenderDistancePlus,
    ReloadChunks,
    /// Was `ToggleMinimap`, which showed or hid the minimap: a key saved for it opens the map.
    #[serde(alias = "ToggleMinimap")]
    OpenMap,
    MinimapZoomIn,
    MinimapZoomOut,
    Zoom,
    /// Throws an item out of the inventory, with Ctrl a whole stack.
    Drop,
    /// Opens the Journal (`ui/menus/journal.rs`). It opened the Codex, now one of its tabs: the
    /// name stays, so that a key saved for it opens the Journal.
    OpenCodex,
    /// Marks the moment in the performance report: the player felt a lag (`perf_report`).
    MarkLag,
    /// The main button of a screen of the mini-games: Ready in the waiting room of a mini-game, or
    /// no longer (`/start`), Play again on the results, Ready between the games of a Game Night,
    /// the button of the cosmetic chosen in the Workshop.
    ToggleReady,
    /// Swaps the items of the two hands: the selected hotbar slot and the off hand, or, in the
    /// open inventory, the slot under the cursor and the off hand.
    SwapHands,
    /// Opens the profile of the player on the official network (`/profile`).
    OpenProfile,
    /// Opens the friends of the account: their list over the game, their screen in the menus
    /// (`crate::friends`).
    OpenFriends,
    /// Opens the threads of Claude, in a world of the player's own (`ui::hud::claude`).
    OpenThreads,
    /// Opens a field at the foot of the screen that writes to Claude, the game going on behind
    /// (`ui::hud::claude::ask`).
    TalkToClaude,
    /// Goes back to the lobby from the waiting room or the results of a mini-game (`/lobby`).
    BackToLobby,
    /// The first to the fifth option of the rules of the waiting room of a mini-game take their
    /// next choice (`/option <id>`), as a click on them does.
    RoomOption1,
    RoomOption2,
    RoomOption3,
    RoomOption4,
    RoomOption5,
    /// Follows the next player in play while the player watches a round of a mini-game, as a left
    /// click does.
    SpectateNext,
    /// Follows the player in play before, as a right click does.
    SpectatePrevious,
    /// Uses the accessory worn in the active slot (`players::accessories::ACTIVE_SLOT`): a
    /// grapple or a rune.
    UseAccessory,
    /// Slides, pressed while sprinting, and rolls, pressed as the player lands from a fall that
    /// hurts: sneak never does either.
    SlideOrRoll,
    /// The spell wheel of a staff: tapped, the glyph ready before is ready again; held, the wheel
    /// of the glyphs shows and picks the ready one (`crate::spells`).
    SpellWheel,
    /// Turns the dampeners of the jetpack on or off (`shared::players::space_moves`), or those of
    /// the ship flown in space (`crate::vehicles::pilot`): off, one coasts on its momentum.
    ToggleDampeners,
    /// Roll the ship flown in space to the left and to the right.
    RollLeft,
    RollRight,
    /// Keeps the ship flown in space beside the body nearest to the middle of the view, or lets it
    /// go.
    LockTarget,
    /// Held at the helm of a ship in space: the mouse turns the view, not the ship.
    FreeLook,
    /// Turns the Architect mode on and off: the world edit of the operators in Creative
    /// (`crate::world_edit`).
    ArchitectMode,
}

/// The actions of the options of the rules of the waiting room, the first option first: Match and
/// up to four of the game's own.
pub const ROOM_OPTIONS: [GameAction; 5] = [
    GameAction::RoomOption1,
    GameAction::RoomOption2,
    GameAction::RoomOption3,
    GameAction::RoomOption4,
    GameAction::RoomOption5,
];

/// The groups the actions are listed in on the Controls tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActionCategory {
    Movement,
    Interface,
    View,
    /// The keys of the network and the mini-games: the waiting rooms, the spectators, the
    /// profile and the friends. Folded on the Controls tab until the player opens it.
    Context,
    Debug,
}

impl ActionCategory {
    /// Every category, in display order.
    pub const ALL: [ActionCategory; 5] = [
        ActionCategory::Movement,
        ActionCategory::Interface,
        ActionCategory::View,
        ActionCategory::Context,
        ActionCategory::Debug,
    ];

    /// The heading of the category on the Controls tab.
    pub fn label(self) -> &'static str {
        match self {
            ActionCategory::Movement => tr("controls.category.movement"),
            ActionCategory::Interface => tr("controls.category.interface"),
            ActionCategory::View => tr("controls.category.view"),
            ActionCategory::Context => tr("controls.cat.context"),
            ActionCategory::Debug => tr("controls.category.debug"),
        }
    }
}

impl GameAction {
    /// Every action but Escape, which always pauses and cannot be rebound, in display order.
    pub const LISTED: [GameAction; 50] = [
        GameAction::MoveForward,
        GameAction::MoveBackward,
        GameAction::MoveLeft,
        GameAction::MoveRight,
        GameAction::Jump,
        GameAction::Sprint,
        GameAction::SlideOrRoll,
        GameAction::ToggleFlyMode,
        GameAction::FlyUp,
        GameAction::FlyDown,
        GameAction::UseAccessory,
        GameAction::SpellWheel,
        GameAction::ToggleDampeners,
        GameAction::RollLeft,
        GameAction::RollRight,
        GameAction::LockTarget,
        GameAction::FreeLook,
        GameAction::ToggleInventory,
        GameAction::Drop,
        GameAction::SwapHands,
        GameAction::OpenChat,
        GameAction::CycleFpsCounter,
        GameAction::OpenMap,
        GameAction::OpenCodex,
        GameAction::ToggleReady,
        GameAction::BackToLobby,
        GameAction::RoomOption1,
        GameAction::RoomOption2,
        GameAction::RoomOption3,
        GameAction::RoomOption4,
        GameAction::RoomOption5,
        GameAction::SpectateNext,
        GameAction::SpectatePrevious,
        GameAction::OpenProfile,
        GameAction::OpenFriends,
        GameAction::OpenThreads,
        GameAction::TalkToClaude,
        GameAction::MinimapZoomIn,
        GameAction::MinimapZoomOut,
        GameAction::ArchitectMode,
        GameAction::ToggleViewMode,
        GameAction::Zoom,
        GameAction::RenderDistanceMinus,
        GameAction::RenderDistancePlus,
        GameAction::ToggleFps,
        GameAction::ToggleChunkDebugMode,
        GameAction::ToggleBlockWireframeDebugMode,
        GameAction::ToggleRaycastDebugMode,
        GameAction::ReloadChunks,
        GameAction::MarkLag,
    ];

    /// The name of the action for the player.
    pub fn name(self) -> &'static str {
        match self {
            GameAction::MoveForward => tr("action.forward"),
            GameAction::MoveBackward => tr("action.backward"),
            GameAction::MoveLeft => tr("action.left"),
            GameAction::MoveRight => tr("action.right"),
            GameAction::Jump => tr("action.jump"),
            GameAction::Sprint => tr("action.sprint"),
            GameAction::Escape => tr("action.pause"),
            GameAction::ToggleFlyMode => tr("action.toggle_fly"),
            GameAction::FlyUp => tr("action.fly_up"),
            GameAction::FlyDown => tr("action.fly_down"),
            GameAction::ToggleInventory => tr("action.inventory"),
            GameAction::Drop => tr("action.drop"),
            GameAction::OpenChat => tr("action.chat"),
            GameAction::CycleFpsCounter => tr("action.fps"),
            GameAction::OpenMap => tr("action.map"),
            GameAction::OpenCodex => tr("action.journal"),
            GameAction::MinimapZoomIn => tr("action.map_zoom_in"),
            GameAction::MinimapZoomOut => tr("action.map_zoom_out"),
            GameAction::ToggleViewMode => tr("action.camera"),
            GameAction::Zoom => tr("action.zoom"),
            GameAction::RenderDistanceMinus => tr("action.render_down"),
            GameAction::RenderDistancePlus => tr("action.render_up"),
            GameAction::ToggleFps => tr("action.debug"),
            GameAction::ToggleChunkDebugMode => tr("action.chunk_borders"),
            GameAction::ToggleBlockWireframeDebugMode => tr("action.wireframe"),
            GameAction::ToggleRaycastDebugMode => tr("action.raycast"),
            GameAction::ReloadChunks => tr("action.reload_chunks"),
            GameAction::MarkLag => tr("action.mark_lag"),
            GameAction::ToggleReady => tr("action.ready"),
            GameAction::BackToLobby => tr("action.back_to_lobby"),
            GameAction::RoomOption1 => tr("action.room_option_1"),
            GameAction::RoomOption2 => tr("action.room_option_2"),
            GameAction::RoomOption3 => tr("action.room_option_3"),
            GameAction::RoomOption4 => tr("action.room_option_4"),
            GameAction::RoomOption5 => tr("action.room_option_5"),
            GameAction::SpectateNext => tr("action.spectate_next"),
            GameAction::SpectatePrevious => tr("action.spectate_previous"),
            GameAction::SwapHands => tr("action.swap_hands"),
            GameAction::OpenProfile => tr("action.profile"),
            GameAction::OpenFriends => tr("action.friends"),
            GameAction::OpenThreads => tr("action.claude_threads"),
            GameAction::TalkToClaude => tr("action.talk_to_claude"),
            GameAction::UseAccessory => tr("action.use_accessory"),
            GameAction::SlideOrRoll => tr("action.slide_or_roll"),
            GameAction::SpellWheel => tr("action.spell_wheel"),
            GameAction::ToggleDampeners => tr("action.toggle_dampeners"),
            GameAction::RollLeft => tr("action.roll_left"),
            GameAction::RollRight => tr("action.roll_right"),
            GameAction::LockTarget => tr("action.lock_target"),
            GameAction::FreeLook => tr("action.free_look"),
            GameAction::ArchitectMode => tr("action.architect"),
        }
    }

    /// The group the action is listed in.
    pub fn category(self) -> ActionCategory {
        match self {
            GameAction::MoveForward
            | GameAction::MoveBackward
            | GameAction::MoveLeft
            | GameAction::MoveRight
            | GameAction::Jump
            | GameAction::Sprint
            | GameAction::ToggleFlyMode
            | GameAction::FlyUp
            | GameAction::FlyDown
            | GameAction::UseAccessory
            | GameAction::SpellWheel
            | GameAction::ToggleDampeners
            | GameAction::RollLeft
            | GameAction::RollRight
            | GameAction::LockTarget
            | GameAction::FreeLook
            | GameAction::SlideOrRoll => ActionCategory::Movement,
            GameAction::Escape
            | GameAction::ToggleInventory
            | GameAction::Drop
            | GameAction::SwapHands
            | GameAction::OpenChat
            | GameAction::CycleFpsCounter
            | GameAction::OpenMap
            | GameAction::OpenCodex
            | GameAction::MinimapZoomIn
            | GameAction::MinimapZoomOut
            | GameAction::ArchitectMode => ActionCategory::Interface,
            GameAction::ToggleReady
            | GameAction::BackToLobby
            | GameAction::RoomOption1
            | GameAction::RoomOption2
            | GameAction::RoomOption3
            | GameAction::RoomOption4
            | GameAction::RoomOption5
            | GameAction::SpectateNext
            | GameAction::SpectatePrevious
            | GameAction::OpenProfile
            | GameAction::OpenFriends
            | GameAction::OpenThreads
            | GameAction::TalkToClaude => ActionCategory::Context,
            GameAction::ToggleViewMode
            | GameAction::Zoom
            | GameAction::RenderDistanceMinus
            | GameAction::RenderDistancePlus => ActionCategory::View,
            GameAction::ToggleFps
            | GameAction::ToggleChunkDebugMode
            | GameAction::ToggleBlockWireframeDebugMode
            | GameAction::ToggleRaycastDebugMode
            | GameAction::ReloadChunks
            | GameAction::MarkLag => ActionCategory::Debug,
        }
    }

    /// The official module the action belongs to (`shared::features::ids`): off in the world,
    /// the Controls tab hides it. `None` for the actions of the core, and for those several
    /// modules share, as `UseAccessory`, which uses a grapple as well as a rune.
    pub fn module(self) -> Option<&'static str> {
        use shared::features::ids;
        match self {
            GameAction::SpellWheel => Some(ids::MAGIC),
            GameAction::RollLeft
            | GameAction::RollRight
            | GameAction::LockTarget
            | GameAction::FreeLook => Some(ids::SPACE_SHIPS),
            GameAction::ToggleReady
            | GameAction::BackToLobby
            | GameAction::RoomOption1
            | GameAction::RoomOption2
            | GameAction::RoomOption3
            | GameAction::RoomOption4
            | GameAction::RoomOption5
            | GameAction::SpectateNext
            | GameAction::SpectatePrevious => Some(ids::MINIGAMES),
            GameAction::MoveForward
            | GameAction::MoveBackward
            | GameAction::MoveLeft
            | GameAction::MoveRight
            | GameAction::Jump
            | GameAction::Sprint
            | GameAction::Escape
            | GameAction::ToggleFps
            | GameAction::CycleFpsCounter
            | GameAction::ToggleViewMode
            | GameAction::ToggleChunkDebugMode
            | GameAction::ToggleFlyMode
            | GameAction::FlyUp
            | GameAction::FlyDown
            | GameAction::ToggleBlockWireframeDebugMode
            | GameAction::ToggleRaycastDebugMode
            | GameAction::ToggleInventory
            | GameAction::OpenChat
            | GameAction::RenderDistanceMinus
            | GameAction::RenderDistancePlus
            | GameAction::ReloadChunks
            | GameAction::OpenMap
            | GameAction::MinimapZoomIn
            | GameAction::MinimapZoomOut
            | GameAction::Zoom
            | GameAction::Drop
            | GameAction::OpenCodex
            | GameAction::MarkLag
            | GameAction::SwapHands
            | GameAction::OpenProfile
            | GameAction::OpenFriends
            | GameAction::OpenThreads
            | GameAction::TalkToClaude
            | GameAction::UseAccessory
            | GameAction::ToggleDampeners
            | GameAction::SlideOrRoll
            | GameAction::ArchitectMode => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The bugs: an action listed twice in the controls, one without a text in the language
    /// (its key shown), two that read the same, or Escape offered to rebind.
    #[test]
    fn every_listed_action_has_a_human_name_and_a_category() {
        let distinct: BTreeSet<_> = GameAction::LISTED.iter().collect();
        assert_eq!(
            distinct.len(),
            GameAction::LISTED.len(),
            "an action listed twice"
        );
        assert!(!GameAction::LISTED.contains(&GameAction::Escape));
        let mut names = BTreeSet::new();
        for action in GameAction::LISTED {
            let name = action.name();
            assert!(
                !name.is_empty() && !name.starts_with("action."),
                "{action:?} has no text: {name:?}"
            );
            assert!(names.insert(name), "{action:?} reads as another: {name:?}");
        }
        assert_eq!(GameAction::Jump.category(), ActionCategory::Movement);
        assert_eq!(GameAction::OpenChat.category(), ActionCategory::Interface);
        assert_eq!(GameAction::ToggleViewMode.category(), ActionCategory::View);
        assert_eq!(GameAction::ReloadChunks.category(), ActionCategory::Debug);
        assert_eq!(GameAction::SpellWheel.category(), ActionCategory::Movement);
        let accessory = GameAction::LISTED
            .iter()
            .position(|&action| action == GameAction::UseAccessory)
            .unwrap();
        assert_eq!(GameAction::LISTED[accessory + 1], GameAction::SpellWheel);
    }

    #[test]
    fn drop_item_is_listed_under_interface_after_the_inventory() {
        assert_eq!(GameAction::Drop.name(), "Drop item");
        assert_eq!(GameAction::Drop.category(), ActionCategory::Interface);
        let inventory = GameAction::LISTED
            .iter()
            .position(|&action| action == GameAction::ToggleInventory)
            .unwrap();
        assert_eq!(GameAction::LISTED[inventory + 1], GameAction::Drop);
    }

    #[test]
    fn the_keys_of_the_network_and_the_mini_games_have_their_own_category() {
        let context: Vec<GameAction> = GameAction::LISTED
            .into_iter()
            .filter(|action| action.category() == ActionCategory::Context)
            .collect();
        assert!(context.contains(&GameAction::ToggleReady));
        assert!(context.contains(&GameAction::BackToLobby));
        assert!(context.contains(&GameAction::OpenProfile));
        assert!(context.contains(&GameAction::OpenFriends));
        assert!(GameAction::LISTED
            .into_iter()
            .filter(|action| action.module() == Some(shared::features::ids::MINIGAMES))
            .all(|action| context.contains(&action)));
        assert_eq!(
            GameAction::ToggleReady.module(),
            Some(shared::features::ids::MINIGAMES)
        );
        assert_eq!(
            GameAction::SpellWheel.module(),
            Some(shared::features::ids::MAGIC)
        );
        assert_eq!(GameAction::Jump.module(), None);
        assert_eq!(GameAction::OpenFriends.module(), None);
    }

    #[test]
    fn a_key_saved_for_the_former_minimap_toggle_opens_the_map() {
        let action: GameAction = ron::from_str("ToggleMinimap").unwrap();
        assert_eq!(action, GameAction::OpenMap);
        assert_eq!(ron::to_string(&action).unwrap(), "OpenMap");
    }
}
