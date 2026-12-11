pub mod account;
pub mod background;
pub mod bench;
pub mod connect_error;
pub mod connecting;
pub mod death;
pub mod friends;
pub mod game_night;
pub mod home;
pub mod hub_update;
pub mod journal;
pub mod multi;
pub mod packs;
pub mod panorama;
pub mod pause;
pub mod player_name;
pub mod profile;
pub mod progress;
pub mod round_results;
pub mod rules;
pub mod servers;
pub mod settings;
pub mod shop;
pub mod skins;
pub mod solo;
pub mod workshop;
pub mod worlds;

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::PrimaryEguiContext;
pub use home::*;
use player_name::{ask_player_name_on_first_launch, AskPlayerName};

use bevy::ecs::system::SystemParam;
use bevy::input_focus::{FocusCause, InputFocus, InputFocusVisible};

use crate::network::leave::Quitting;
use crate::network::session::{SessionEnd, SessionOrigin};
use crate::state::{GameState, MenuCamera};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::credits::{scroll_credits, Credits};
use crate::ui::widgets::dialog::{CloseRequest, DialogRoot};
use crate::ui::widgets::drawer::Drawer;
use crate::ui::widgets::hints::{hint_bar, Hint};
use crate::ui::widgets::list::ListCard;
use crate::ui::widgets::text_field::text_field_focused;

/// The screen of the menus shown, `Disabled` outside the menus.
#[derive(Clone, Copy, Default, Eq, PartialEq, Debug, Hash, States)]
pub enum MenuState {
    Main,
    Solo,
    Multi,
    /// The Hosted worlds tab of the Multiplayer screen.
    Hosted,
    Settings,
    /// The error card of a session that failed.
    ConnectError,
    /// The update of the hub an admin started from the error card (`hub_update`).
    HubUpdate,
    /// The skins, and the preview of the chosen one.
    Skins,
    /// The games of the official network this computer can play (`crate::bench`).
    Bench,
    /// The packs and the official modules: those installed, from the main menu, or those of a
    /// world, from the Singleplayer screen (`packs`, `packs::PacksScreenContext`).
    Packs,
    /// The making of a new world: its experience, its packs and its rules (`solo::new_world`).
    NewWorld,
    #[default]
    Disabled,
}

pub fn menu_plugin(app: &mut App) {
    app.init_state::<MenuState>()
        // a session that failed after a transfer goes back to its lobby before a screen opens
        .add_systems(
            OnEnter(GameState::Menu),
            (
                crate::network::transfer::retry_the_lobby,
                menu_setup,
                // after the first screen was chosen, which it takes the place of
                crate::bench::autostart,
            )
                .chain(),
        )
        // Systems to handle the main menu screen
        .add_systems(
            OnEnter(MenuState::Main),
            // after the main menu, whose focus the dialog gives back when it closes
            (
                home_setup,
                ask_player_name_on_first_launch.run_if(resource_exists::<AskPlayerName>),
            )
                .chain(),
        )
        .add_systems(
            Update,
            open_quit_dialog_on_escape
                // the Escape that skips the credits does not ask to quit
                .before(scroll_credits)
                // a page cannot quit
                .run_if(|| !crate::web::IS_WEB)
                .run_if(in_state(MenuState::Main))
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        )
        .add_systems(
            Update,
            (fit_the_logo, light_the_version).run_if(in_state(MenuState::Main)),
        )
        .add_observer(activate_main_menu_button)
        .add_systems(
            Update,
            escape_button
                // and over a session loaded behind the Singleplayer screen
                .run_if(
                    in_state(GameState::Menu)
                        .or_else(resource_exists::<crate::network::prepare::Backstage>),
                )
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        );
    connecting::connecting_plugin(app);
    connect_error::connect_error_plugin(app);
    hub_update::hub_update_plugin(app);
    settings::settings_plugin(app);
    solo::solo_plugin(app);
    multi::multi_plugin(app);
    packs::plugin(app);
    rules::plugin(app);
    journal::plugin(app);
    skins::skins_plugin(app);
    bench::bench_menu_plugin(app);
    friends::plugin(app);
    crate::bench::bench_plugin(app);
    panorama::panorama_plugin(app);
    account::account_screen_plugin(app);
}

/// Whether a dialog or a drawer (that of the friends) is open, or the card of the quit shows
/// (`Quitting`): the key handlers of the screens behind them stand down.
pub fn modal_open(
    dialogs: Query<(), Or<(With<DialogRoot>, With<Credits>, With<Drawer>)>>,
    quitting: Option<Res<Quitting>>,
) -> bool {
    !dialogs.is_empty() || quitting.is_some()
}

/// Spawns the camera of the menus and opens their first screen.
fn menu_setup(
    end: Option<Res<SessionEnd>>,
    transfer: Option<Res<crate::network::transfer::PendingTransfer>>,
    bench: Option<Res<crate::bench::BenchSession>>,
    backstage: Option<Res<crate::network::prepare::Backstage>>,
    mut menu_state: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    commands.spawn((
        Camera2d,
        MenuCamera,
        PrimaryEguiContext,
        DespawnOnExit(GameState::Menu),
    ));
    // the session loaded behind the Singleplayer screen left: the screen stays as it is
    if crate::network::prepare::back_from_backstage(backstage.as_deref(), &mut commands) {
        return;
    }
    // the menus are only passed through on the way to another server
    if transfer.is_some() {
        return;
    }
    menu_state.set(bench::bench_menu_instead(
        first_menu(end.as_deref()),
        bench.as_deref(),
    ));
}

/// The first screen of the menus: the error card of a session that failed, the list a cancelled
/// session came from, else the main menu.
pub fn first_menu(end: Option<&SessionEnd>) -> MenuState {
    match end {
        Some(SessionEnd { error: Some(_), .. }) => MenuState::ConnectError,
        Some(SessionEnd {
            origin,
            error: None,
        }) => list_of(origin),
        _ => MenuState::Main,
    }
}

/// The list a session was started from: the worlds, the servers or the hosted worlds; the main
/// menu for the official network, opened by its button.
pub fn list_of(origin: &SessionOrigin) -> MenuState {
    if origin.is_world() {
        MenuState::Solo
    } else if origin.realm().is_some() && origin.network().is_none() {
        MenuState::Hosted
    } else {
        MenuState::Multi
    }
}

/// The card a list screen focuses on opening: its session's origin, which it then forgets.
/// `world` tells the world list from the server list.
fn returning_card(end: Option<&SessionEnd>, world: bool) -> Option<String> {
    end.filter(|end| end.origin.is_world() == world)
        .map(|end| end.origin.name().to_string())
}

/// Escape on a list screen goes back to the main menu, unless the menus are left this frame
/// (a join or a world started in the same frame).
fn escape_button(
    keys: Res<ButtonInput<KeyCode>>,
    menu_state: ResMut<State<MenuState>>,
    mut next_menu_state: ResMut<NextState<MenuState>>,
    game: Res<NextState<GameState>>,
) {
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        match menu_state.get() {
            MenuState::Solo
            | MenuState::Multi
            | MenuState::Hosted
            | MenuState::Skins
            | MenuState::Bench => next_menu_state.set(MenuState::Main),
            // The settings close themselves
            _ => (),
        }
    }
}

/// A text of a menu screen, which breaks a long word rather than leave its box.
fn text(content: &str, size: f32, color: Color, font: &Handle<Font>) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
    )
}

/// The card that takes the focus once the card `name` of a list of `names` is gone: the next
/// one, else the previous.
fn neighbour(names: &[String], name: &str) -> Option<String> {
    let index = names.iter().position(|other| other == name)?;
    names
        .get(index + 1)
        .or_else(|| {
            index
                .checked_sub(1)
                .and_then(|previous| names.get(previous))
        })
        .cloned()
}

/// The key hints of a list screen, named by the marker of its hint bar: those shown while a card
/// of the list has the focus, those shown otherwise, those shown while the list is empty, and
/// those shown while it cannot be read.
trait ListHints: Component + Default {
    const CARDS: &'static [Hint];
    /// The hints while a `LockedCard` has the focus: those of the cards without the keys that
    /// change it.
    const LOCKED_CARD: &'static [Hint] = Self::CARDS;
    const SCREEN: &'static [Hint];
    const EMPTY: &'static [Hint] = Self::SCREEN;
    const UNREADABLE: &'static [Hint] = Self::SCREEN;
}

/// On the list of a list screen without a card: its hint bar shows `ListHints::EMPTY`, without
/// the keys that do nothing then.
#[derive(Component)]
struct ListEmpty;

/// On the list of a list screen whose file cannot be read: its hint bar shows
/// `ListHints::UNREADABLE`, without the keys that do nothing then.
#[derive(Component)]
struct ListUnreadable;

/// On a card of a list screen that cannot be removed nor edited (the official server): its hint
/// bar shows `ListHints::LOCKED_CARD` while it has the focus.
#[derive(Component)]
struct LockedCard;

/// Which key hints the hint bar of a list screen shows.
#[derive(Component, PartialEq, Eq, Clone, Copy)]
enum HintsShown {
    /// A card has the focus.
    Cards,
    /// A `LockedCard` has it.
    LockedCard,
    /// Anything else has it.
    Elsewhere,
    /// The list is empty.
    Empty,
    /// The list cannot be read.
    Unreadable,
}

/// The hint bar of the list screen `S`, with the hints for anything but a card.
fn list_hint_bar<S: ListHints>(assets: &AssetServer) -> impl Bundle {
    (
        hint_bar(
            S::SCREEN,
            assets.load(FONT_PATH),
            assets.load(MONO_FONT_PATH),
        ),
        HintsShown::Elsewhere,
        S::default(),
    )
}

/// Keeps the hint bar of the list screen `S` on the hints of the cards while a card has the
/// focus, on those of an unreadable or an empty list while it is one, and on those of the screen
/// otherwise.
fn follow_focus_with_hints<S: ListHints>(
    focus: Res<InputFocus>,
    cards: Query<Has<LockedCard>, With<ListCard>>,
    unreadable: Query<(), With<ListUnreadable>>,
    empty: Query<(), With<ListEmpty>>,
    bars: Query<(Entity, &HintsShown, &ChildOf), With<S>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let wanted = if !unreadable.is_empty() {
        HintsShown::Unreadable
    } else if !empty.is_empty() {
        HintsShown::Empty
    } else if let Some(locked) = focus.get().and_then(|entity| cards.get(entity).ok()) {
        if locked {
            HintsShown::LockedCard
        } else {
            HintsShown::Cards
        }
    } else {
        HintsShown::Elsewhere
    };
    let Ok((bar, &shown, child_of)) = bars.single() else {
        return;
    };
    if shown == wanted {
        return;
    }
    let hints = match wanted {
        HintsShown::Cards => S::CARDS,
        HintsShown::LockedCard => S::LOCKED_CARD,
        HintsShown::Elsewhere => S::SCREEN,
        HintsShown::Empty => S::EMPTY,
        HintsShown::Unreadable => S::UNREADABLE,
    };
    commands.entity(bar).despawn();
    commands.spawn((
        hint_bar(hints, assets.load(FONT_PATH), assets.load(MONO_FONT_PATH)),
        wanted,
        S::default(),
        ChildOf(child_of.parent()),
    ));
}

/// Where the focus goes once the cards of a list screen were built again. A dialog still open
/// (not closing) keeps it.
#[derive(SystemParam)]
struct ListFocus<'w, 's> {
    focus: ResMut<'w, InputFocus>,
    visible: ResMut<'w, InputFocusVisible>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    open_dialogs: Query<'w, 's, (), (With<DialogRoot>, Without<CloseRequest>)>,
}

impl ListFocus<'_, '_> {
    /// Puts the focus on `entity`; on a card reached by the keyboard, with its ring.
    fn set(&mut self, entity: Entity, card: bool) {
        if !self.open_dialogs.is_empty() {
            return;
        }
        self.focus.set(entity, FocusCause::Navigated);
        // reached by the keyboard, the card shows its ring; a click leaves it hidden
        let typed = self.keys.get_just_pressed().next().is_some()
            || self.keys.get_just_released().next().is_some();
        if card && typed {
            self.visible.0 = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::network::session::{ConnectError, SessionEnd, SessionOrigin};

    #[test]
    fn the_menus_open_where_a_cancelled_session_came_from() {
        let cancelled = |origin| SessionEnd {
            origin,
            error: None,
        };
        let world = SessionOrigin::World {
            name: "Survie".into(),
        };
        let server = SessionOrigin::Server {
            name: "Friends".into(),
            ip: "127.0.0.1:8000".into(),
            address: "127.0.0.1:8000".parse().unwrap(),
            realm: None,
            network: None,
        };
        assert_eq!(first_menu(None), MenuState::Main);
        assert_eq!(first_menu(Some(&cancelled(world))), MenuState::Solo);
        assert_eq!(
            first_menu(Some(&cancelled(server.clone()))),
            MenuState::Multi
        );
        let hosted = SessionOrigin::Server {
            name: "Castle".into(),
            ip: String::new(),
            address: "0.0.0.0:0".parse().unwrap(),
            realm: Some(uuid::Uuid::from_u128(1)),
            network: None,
        };
        assert_eq!(first_menu(Some(&cancelled(hosted))), MenuState::Hosted);
        let failed = SessionEnd {
            origin: server,
            error: Some(ConnectError::NoAnswer),
        };
        assert_eq!(first_menu(Some(&failed)), MenuState::ConnectError);
    }

    #[test]
    fn a_list_focuses_the_card_its_session_came_from() {
        let cancelled = SessionEnd {
            origin: SessionOrigin::World {
                name: "Survie".into(),
            },
            error: None,
        };
        assert_eq!(
            returning_card(Some(&cancelled), true).as_deref(),
            Some("Survie")
        );
        assert_eq!(returning_card(Some(&cancelled), false), None);
        assert_eq!(returning_card(None, true), None);
    }

    /// What Escape on the Multiplayer screen asks of the menus, in a frame that has already
    /// asked to leave them for the connecting card when `leaving`.
    fn escape_on_multi(leaving: bool) -> NextState<MenuState> {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<GameState>()
            .insert_state(MenuState::Multi)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(
                Update,
                (
                    move |mut game: ResMut<NextState<GameState>>| {
                        if leaving {
                            game.set(GameState::PreGameLoading);
                        }
                    },
                    escape_button,
                )
                    .chain(),
            );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.world().resource::<NextState<MenuState>>().clone()
    }

    #[test]
    fn escape_stands_down_in_the_frame_the_menus_are_left() {
        assert!(matches!(
            escape_on_multi(false),
            NextState::Pending(MenuState::Main)
        ));
        assert!(matches!(escape_on_multi(true), NextState::Unchanged));
    }

    #[test]
    fn a_deleted_card_hands_the_focus_to_the_next_else_the_previous() {
        let names: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        assert_eq!(neighbour(&names, "A").as_deref(), Some("B"));
        assert_eq!(neighbour(&names, "B").as_deref(), Some("C"));
        assert_eq!(neighbour(&names, "C").as_deref(), Some("B"));
        assert_eq!(neighbour(&names[..1], "A"), None);
        assert_eq!(neighbour(&names, "Z"), None);
    }
}
