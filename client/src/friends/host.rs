//! Opening the world of the player to its friends from the UI, and closing it: what the game
//! menu and the friends' drawer both do, on `network::friends::FriendsHosting`.

use bevy::{clipboard::Clipboard, ecs::system::SystemParam, prelude::*};

use crate::account::Account;
use crate::i18n::tr;
use crate::network::friends::{close_to_friends, open_to_friends, FriendsHosting};
use crate::network::{LocalServerAddress, LocalSoloHost};
use crate::ui::assets::FONT_PATH;
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// What a control of the world open to friends asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostingAction {
    /// Opens the world to friends through the hub's relay, or closes it.
    Toggle,
    /// Copies the code of the world, while it is open.
    CopyCode,
}

/// What the controls of the world open to friends work on.
#[derive(SystemParam)]
pub struct HostingControls<'w> {
    friends: Option<ResMut<'w, FriendsHosting>>,
    account: Option<Res<'w, Account>>,
    server: Option<Res<'w, LocalServerAddress>>,
    solo: Option<Res<'w, LocalSoloHost>>,
    clipboard: Option<ResMut<'w, Clipboard>>,
}

impl HostingControls<'_> {
    /// The world open to friends, in a session that has one.
    pub fn hosting(&self) -> Option<&FriendsHosting> {
        self.friends.as_deref()
    }

    /// Opens the world to friends with the account, or closes it; copies its code. A player
    /// without an account is told to log in, and a copy says whether it was made.
    pub fn act(&mut self, action: HostingAction, commands: &mut Commands, assets: &AssetServer) {
        let Some(friends) = self.friends.as_deref_mut() else {
            return;
        };
        let toast = |commands: &mut Commands, text: &str, kind| {
            show_toast(commands, text, kind, assets.load(FONT_PATH));
        };
        match (action, &*friends) {
            (HostingAction::Toggle, FriendsHosting::Closed) => {
                match (self.account.as_deref(), self.server.as_deref()) {
                    (Some(Account::LoggedIn(file)), Some(server)) => {
                        open_to_friends(friends, file, server.0);
                    }
                    (Some(Account::LoggedIn(_)), None) => {}
                    _ => toast(commands, tr("friends.log_in"), ToastKind::Info),
                }
            }
            (HostingAction::Toggle, FriendsHosting::Open { .. }) => {
                close_to_friends(friends, self.solo.as_deref(), self.account.as_deref());
            }
            (HostingAction::CopyCode, FriendsHosting::Open { code, .. }) => {
                let copied = self
                    .clipboard
                    .as_deref_mut()
                    .is_some_and(|clipboard| clipboard.set_text(code.clone()).is_ok());
                if copied {
                    toast(commands, tr("friends.copied"), ToastKind::Info);
                } else {
                    toast(commands, tr("friends.copy_failed"), ToastKind::Error);
                }
            }
            _ => {}
        }
    }
}
